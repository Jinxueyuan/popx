//! 手势识别状态机。**纯逻辑**：不碰任何 Win32 API（系统参数由外部注入），可在单测中直接驱动。

use crate::hooks::{KeyboardEvent, MouseEvent, MouseKind};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetectorParams {
    /// 拖拽判定阈值（物理像素）
    pub drag_threshold_px: i32,
    /// 双击时间（ms）
    pub double_click_time_ms: u32,
    /// 双击矩形宽/高（物理像素）
    pub double_click_size: i32,
    /// 长按触发时间（ms）
    pub long_press_ms: u32,
    /// Shift+单击是否识别为扩展选区触发
    pub shift_click: bool,
}

impl DetectorParams {
    /// 从 Windows 系统参数构造（唯一碰 Win32 的函数；单测不走这里）。
    pub fn from_system(dpi_scale: f64) -> Self {
        // SAFETY: 这些查询无参数约束，只读系统设置。
        let (dc_time, dc_w, dc_h) = unsafe {
            use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
            use windows::Win32::UI::WindowsAndMessaging::{
                GetSystemMetrics, SM_CXDOUBLECLK, SM_CYDOUBLECLK,
            };
            (
                GetDoubleClickTime(),
                GetSystemMetrics(SM_CXDOUBLECLK),
                GetSystemMetrics(SM_CYDOUBLECLK),
            )
        };

        let drag = ((10.0 * dpi_scale).round() as i32).max(10);
        Self {
            drag_threshold_px: drag,
            double_click_time_ms: if dc_time == 0 { 500 } else { dc_time },
            double_click_size: dc_w.max(dc_h).max(4),
            long_press_ms: 500,
            // 由 selection::run 按 config.trigger.shift_click 覆盖
            shift_click: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesture {
    Drag { up: Point },
    DoubleClick { up: Point },
    TripleClick { up: Point },
    LongPress { point: Point },
    /// Shift+单击（扩展选区触发）
    ShiftClick { up: Point },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Output {
    None,
    /// 产生候选（触发选区采集）
    Gesture(Gesture),
    /// 弹条可见期间发生了「应隐藏弹条」的外部交互
    DismissPopup,
}

enum State {
    Idle,
    Armed {
        down: Point,
        down_time: u32,
        /// 按下期间最大位移（切比雪夫距离）
        move_dist: i32,
        /// 按下时修饰键抑制
        suppressed: bool,
    },
}

pub struct Detector {
    params: DetectorParams,
    state: State,
    /// (上次抬手位置, 时间, 连击计数)
    last_click: Option<(Point, u32, u8)>,
}

fn chebyshev(a: Point, b: Point) -> i32 {
    (a.x - b.x).abs().max((a.y - b.y).abs())
}

impl Detector {
    pub fn new(params: DetectorParams) -> Self {
        Self {
            params,
            state: State::Idle,
            last_click: None,
        }
    }

    /// 鼠标事件输入。`suppressed` 由调用方按 `config.trigger.modifier_suppress` 与事件修饰键算出。
    /// popup_visible/popup_rect 用于弹条可见期判定（M3 接入，先传 false/None）。
    pub fn on_mouse(
        &mut self,
        ev: &MouseEvent,
        popup_visible: bool,
        popup_rect: Option<(i32, i32, i32, i32)>,
        suppressed: bool,
    ) -> Output {
        // 我们自己注入的输入一律忽略
        if ev.injected {
            return Output::None;
        }

        match ev.kind {
            MouseKind::LButtonDown => {
                if popup_visible {
                    let inside = match popup_rect {
                        Some((l, t, r, b)) => ev.x >= l && ev.x < r && ev.y >= t && ev.y < b,
                        None => false,
                    };
                    if !inside {
                        return Output::DismissPopup;
                    }
                }
                self.state = State::Armed {
                    down: Point { x: ev.x, y: ev.y },
                    down_time: ev.time_ms,
                    move_dist: 0,
                    suppressed,
                };
                Output::None
            }
            MouseKind::LButtonUp => {
                let (down, move_dist, was_suppressed) = match self.state {
                    State::Armed {
                        down,
                        move_dist,
                        suppressed,
                        ..
                    } => (down, move_dist, suppressed),
                    State::Idle => return Output::None,
                };
                self.state = State::Idle;

                if was_suppressed {
                    return Output::None;
                }

                let up = Point { x: ev.x, y: ev.y };
                let dist = chebyshev(up, down).max(move_dist);
                if dist >= self.params.drag_threshold_px {
                    return Output::Gesture(Gesture::Drag { up });
                }

                // Shift+单击：独立手势，不进连击链（last_click 不更新）
                if self.params.shift_click && ev.shift {
                    return Output::Gesture(Gesture::ShiftClick { up });
                }

                // 视为一次 click：连击链计数
                let count = match self.last_click {
                    Some((prev, time, c))
                        if (up.x - prev.x).abs() <= self.params.double_click_size
                            && (up.y - prev.y).abs() <= self.params.double_click_size
                            && ev.time_ms.saturating_sub(time)
                                <= self.params.double_click_time_ms =>
                    {
                        c.saturating_add(1)
                    }
                    _ => 1,
                };

                match count {
                    2 => {
                        self.last_click = Some((up, ev.time_ms, 2));
                        Output::Gesture(Gesture::DoubleClick { up })
                    }
                    3 => {
                        self.last_click = None;
                        Output::Gesture(Gesture::TripleClick { up })
                    }
                    _ => {
                        self.last_click = Some((up, ev.time_ms, count));
                        Output::None
                    }
                }
            }
            MouseKind::Move => {
                if let State::Armed {
                    down,
                    down_time,
                    move_dist,
                    suppressed,
                } = self.state
                {
                    let d = chebyshev(Point { x: ev.x, y: ev.y }, down).max(move_dist);
                    self.state = State::Armed {
                        down,
                        down_time,
                        move_dist: d,
                        suppressed,
                    };
                }
                Output::None
            }
            MouseKind::Wheel => {
                if popup_visible {
                    Output::DismissPopup
                } else {
                    Output::None
                }
            }
        }
    }

    /// 键盘事件（弹条可见时任意真实按键 → DismissPopup；平时 None）。M4 扩展键盘控制模式。
    pub fn on_key(&mut self, ev: &KeyboardEvent, popup_visible: bool) -> Output {
        if ev.injected {
            return Output::None;
        }
        if popup_visible && ev.vk != 0 {
            Output::DismissPopup
        } else {
            Output::None
        }
    }

    /// 长按超时检查：detector 线程在 recv_timeout 到期时调用。
    pub fn on_timeout(&mut self, now_ms: u32) -> Output {
        if let State::Armed {
            down,
            down_time,
            move_dist,
            suppressed,
        } = self.state
        {
            if !suppressed
                && now_ms.saturating_sub(down_time) >= self.params.long_press_ms
                && move_dist < self.params.drag_threshold_px
            {
                self.state = State::Idle;
                return Output::Gesture(Gesture::LongPress { point: down });
            }
        }
        Output::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> DetectorParams {
        DetectorParams {
            drag_threshold_px: 10,
            double_click_time_ms: 500,
            double_click_size: 8,
            long_press_ms: 500,
            shift_click: false,
        }
    }

    fn ev(kind: MouseKind, x: i32, y: i32, time_ms: u32) -> MouseEvent {
        MouseEvent {
            kind,
            x,
            y,
            time_ms,
            injected: false,
            shift: false,
            ctrl: false,
            alt: false,
        }
    }

    fn click(d: &mut Detector, x: i32, y: i32, t: u32) -> Output {
        d.on_mouse(&ev(MouseKind::LButtonDown, x, y, t), false, None, false);
        d.on_mouse(&ev(MouseKind::LButtonUp, x, y, t + 10), false, None, false)
    }

    /// Shift 按住的单击（down/up 都带 shift）。
    fn shift_click(d: &mut Detector, x: i32, y: i32, t: u32) -> Output {
        let mut down = ev(MouseKind::LButtonDown, x, y, t);
        down.shift = true;
        let mut up = ev(MouseKind::LButtonUp, x, y, t + 10);
        up.shift = true;
        d.on_mouse(&down, false, None, false);
        d.on_mouse(&up, false, None, false)
    }

    fn params_with_shift_click() -> DetectorParams {
        DetectorParams {
            shift_click: true,
            ..params()
        }
    }

    #[test]
    fn drag_generates_candidate() {
        let mut d = Detector::new(params());
        assert_eq!(
            d.on_mouse(&ev(MouseKind::LButtonDown, 100, 100, 1000), false, None, false),
            Output::None
        );
        assert_eq!(
            d.on_mouse(&ev(MouseKind::Move, 110, 100, 1050), false, None, false),
            Output::None
        );
        assert_eq!(
            d.on_mouse(&ev(MouseKind::LButtonUp, 115, 100, 1100), false, None, false),
            Output::Gesture(Gesture::Drag {
                up: Point { x: 115, y: 100 }
            })
        );
    }

    #[test]
    fn small_move_is_click_not_drag() {
        let mut d = Detector::new(params());
        d.on_mouse(&ev(MouseKind::LButtonDown, 100, 100, 1000), false, None, false);
        let out = d.on_mouse(&ev(MouseKind::LButtonUp, 103, 100, 1050), false, None, false);
        assert_eq!(out, Output::None);
    }

    #[test]
    fn double_click_chain() {
        let mut d = Detector::new(params());
        assert_eq!(click(&mut d, 100, 100, 1000), Output::None);
        assert_eq!(
            click(&mut d, 102, 100, 1100),
            Output::Gesture(Gesture::DoubleClick {
                up: Point { x: 102, y: 100 }
            })
        );
    }

    #[test]
    fn triple_click_chain() {
        let mut d = Detector::new(params());
        assert_eq!(click(&mut d, 100, 100, 1000), Output::None);
        assert_eq!(
            click(&mut d, 100, 100, 1100),
            Output::Gesture(Gesture::DoubleClick {
                up: Point { x: 100, y: 100 }
            })
        );
        assert_eq!(
            click(&mut d, 100, 100, 1200),
            Output::Gesture(Gesture::TripleClick {
                up: Point { x: 100, y: 100 }
            })
        );
    }

    #[test]
    fn double_click_too_far_apart() {
        let mut d = Detector::new(params());
        assert_eq!(click(&mut d, 100, 100, 1000), Output::None);
        // 20px > double_click_size(8) → 计数重置为 1，仍是单击
        assert_eq!(click(&mut d, 120, 100, 1100), Output::None);
    }

    #[test]
    fn long_press_timeout() {
        let mut d = Detector::new(params());
        d.on_mouse(&ev(MouseKind::LButtonDown, 100, 100, 1000), false, None, false);
        assert_eq!(
            d.on_timeout(1501),
            Output::Gesture(Gesture::LongPress {
                point: Point { x: 100, y: 100 }
            })
        );

        // 移动超过阈值 → 不触发长按
        let mut d = Detector::new(params());
        d.on_mouse(&ev(MouseKind::LButtonDown, 100, 100, 1000), false, None, false);
        d.on_mouse(&ev(MouseKind::Move, 100, 200, 1200), false, None, false);
        assert_eq!(d.on_timeout(1501), Output::None);
    }

    #[test]
    fn modifier_suppress_ctrl() {
        let mut d = Detector::new(params());
        d.on_mouse(&ev(MouseKind::LButtonDown, 100, 100, 1000), false, None, true);
        assert_eq!(
            d.on_mouse(&ev(MouseKind::LButtonUp, 100, 100, 1050), false, None, true),
            Output::None
        );
        // 也不该影响后续连击链
        assert_eq!(click(&mut d, 100, 100, 2000), Output::None);
    }

    #[test]
    fn injected_ignored() {
        let mut d = Detector::new(params());
        let mut down = ev(MouseKind::LButtonDown, 100, 100, 1000);
        down.injected = true;
        let mut up = ev(MouseKind::LButtonUp, 300, 300, 1050);
        up.injected = true;
        assert_eq!(d.on_mouse(&down, false, None, false), Output::None);
        assert_eq!(d.on_mouse(&up, false, None, false), Output::None);
    }

    #[test]
    fn wheel_dismisses_popup() {
        let mut d = Detector::new(params());
        assert_eq!(
            d.on_mouse(&ev(MouseKind::Wheel, 10, 10, 1000), true, None, false),
            Output::DismissPopup
        );
    }

    #[test]
    fn key_dismisses_popup() {
        let mut d = Detector::new(params());
        let k = KeyboardEvent {
            vk: 0x41,
            injected: false,
        };
        assert_eq!(d.on_key(&k, true), Output::DismissPopup);
        assert_eq!(d.on_key(&k, false), Output::None);
    }

    #[test]
    fn shift_click_enabled_emits_gesture() {
        let mut d = Detector::new(params_with_shift_click());
        assert_eq!(
            shift_click(&mut d, 100, 100, 1000),
            Output::Gesture(Gesture::ShiftClick {
                up: Point { x: 100, y: 100 }
            })
        );
    }

    #[test]
    fn shift_click_disabled_is_plain_click() {
        let mut d = Detector::new(params());
        assert_eq!(shift_click(&mut d, 100, 100, 1000), Output::None);
    }

    #[test]
    fn shift_click_does_not_break_double_click_chain() {
        let mut d = Detector::new(params_with_shift_click());
        // shift 单击独立成手势
        assert_eq!(
            shift_click(&mut d, 100, 100, 1000),
            Output::Gesture(Gesture::ShiftClick {
                up: Point { x: 100, y: 100 }
            })
        );
        // 后续普通两次点击仍能连成双击（shift 单击没进连击链）
        assert_eq!(click(&mut d, 100, 100, 2000), Output::None);
        assert_eq!(
            click(&mut d, 101, 100, 2100),
            Output::Gesture(Gesture::DoubleClick {
                up: Point { x: 101, y: 100 }
            })
        );
    }
}
