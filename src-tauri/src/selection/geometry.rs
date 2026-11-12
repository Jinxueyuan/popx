//! 弹条定位：纯几何计算，不碰 Win32，可在单测里用手造 Monitor 驱动。

/// 一台显示器（物理像素）。work_* 为工作区（排除任务栏）。
#[derive(Debug, Clone, Copy)]
pub struct Monitor {
    // 完整显示器矩形：定位只用工作区，保留给后续吸附/多屏逻辑
    #[allow(dead_code)]
    pub left: i32,
    #[allow(dead_code)]
    pub top: i32,
    #[allow(dead_code)]
    pub right: i32,
    #[allow(dead_code)]
    pub bottom: i32,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
}

/// 计算弹条左上角位置。
///
/// - `rects` 非空：锚点 = 全部矩形并集（上方偏好用并集 top，下方用并集 bottom，水平取并集中心）
/// - `rects` 空：锚点 = `fallback_point`（鼠标抬起点）
/// - `prefer_above=true` 先试上方（弹条底边 = 锚点 y - gap），放不下翻下方；`false` 反之
/// - 两边都放不下：夹进工作区
/// - 水平：以锚点 x 居中，夹进 `[work_left, work_right - w]`；显示器比弹条窄时 `left = work_left`
pub fn compute_popup_pos(
    popup_size: (i32, i32),
    rects: &[(i32, i32, i32, i32)],
    fallback_point: (i32, i32),
    monitor: &Monitor,
    prefer_above: bool,
    gap: i32,
) -> (i32, i32) {
    let (w, h) = popup_size;

    let (anchor_x, anchor_top, anchor_bottom) = match rects.first() {
        Some(&(l0, t0, r0, b0)) => {
            let (mut l, mut t, mut r, mut b) = (l0, t0, r0, b0);
            for &(rl, rt, rr, rb) in &rects[1..] {
                l = l.min(rl);
                t = t.min(rt);
                r = r.max(rr);
                b = b.max(rb);
            }
            (l + (r - l) / 2, t, b)
        }
        None => (fallback_point.0, fallback_point.1, fallback_point.1),
    };

    let x = clamp_axis(
        anchor_x - w / 2,
        monitor.work_left,
        monitor.work_right - w,
    );

    let above = anchor_top - gap - h;
    let below = anchor_bottom + gap;
    let fits_above = above >= monitor.work_top;
    let fits_below = below + h <= monitor.work_bottom;

    let y = if prefer_above {
        if fits_above {
            above
        } else if fits_below {
            below
        } else {
            clamp_axis(above, monitor.work_top, monitor.work_bottom - h)
        }
    } else if fits_below {
        below
    } else if fits_above {
        above
    } else {
        clamp_axis(below, monitor.work_top, monitor.work_bottom - h)
    };

    (x, y)
}

/// 夹取；区间为空（工作区比弹条还小）时贴住下界。
fn clamp_axis(v: i32, min: i32, max: i32) -> i32 {
    if max < min { min } else { v.clamp(min, max) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor() -> Monitor {
        Monitor {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            work_left: 0,
            work_top: 0,
            work_right: 1920,
            work_bottom: 1040,
        }
    }

    #[test]
    fn above_basic() {
        let m = monitor();
        let pos = compute_popup_pos(
            (80, 40),
            &[(100, 100, 200, 120)],
            (0, 0),
            &m,
            true,
            6,
        );
        // 底边 = 100 - 6 = 94 → top = 54；水平中心 150 → left = 110
        assert_eq!(pos, (110, 54));
    }

    #[test]
    fn flips_below_when_no_room_above() {
        let m = monitor();
        let pos = compute_popup_pos(
            (80, 40),
            &[(100, 10, 200, 30)],
            (0, 0),
            &m,
            true,
            6,
        );
        assert_eq!(pos, (110, 36));
    }

    #[test]
    fn prefer_below_flips_above() {
        let m = monitor();
        let pos = compute_popup_pos(
            (80, 40),
            &[(100, 1000, 200, 1020)],
            (0, 0),
            &m,
            false,
            6,
        );
        // 下方 1026+40 超出 1040 → 翻上方：1000-6-40 = 954
        assert_eq!(pos, (110, 954));
    }

    #[test]
    fn clamped_horizontally() {
        let m = monitor();
        let pos = compute_popup_pos(
            (80, 40),
            &[(0, 100, 20, 120)],
            (0, 0),
            &m,
            true,
            6,
        );
        assert_eq!(pos, (0, 54));
    }

    #[test]
    fn clamped_vertically_when_no_room_either_side() {
        let mut m = monitor();
        m.work_bottom = 50;
        let pos = compute_popup_pos(
            (80, 40),
            &[(100, 10, 200, 30)],
            (0, 0),
            &m,
            true,
            6,
        );
        // 上方 -36、下方 36(+40=76) 都放不下 → 夹进 [0, 10]
        assert_eq!(pos, (110, 0));
    }

    #[test]
    fn negative_coordinate_monitor() {
        let m = Monitor {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
            work_left: -1920,
            work_top: 0,
            work_right: 0,
            work_bottom: 1040,
        };
        let pos = compute_popup_pos(
            (80, 40),
            &[(-1800, 100, -1700, 120)],
            (0, 0),
            &m,
            true,
            6,
        );
        assert_eq!(pos, (-1790, 54));
    }

    #[test]
    fn empty_rects_uses_fallback_point() {
        let m = monitor();
        let pos = compute_popup_pos((80, 40), &[], (500, 500), &m, true, 6);
        // 底边 = 500 - 6 = 494 → top = 454；水平 left = 460
        assert_eq!(pos, (460, 454));
    }

    #[test]
    fn taskbar_at_top() {
        let mut m = monitor();
        m.work_top = 48;
        let pos = compute_popup_pos(
            (80, 40),
            &[(500, 0, 600, 20)],
            (0, 0),
            &m,
            true,
            6,
        );
        // 上方 -46 越界 → 翻下方 20+6 = 26
        assert_eq!(pos, (510, 26));
    }

    #[test]
    fn union_of_multiple_rects() {
        let m = monitor();
        let pos = compute_popup_pos(
            (80, 40),
            &[(100, 100, 200, 120), (300, 200, 400, 220)],
            (0, 0),
            &m,
            true,
            6,
        );
        // 并集 (100,100)-(400,220)：中心 250、上边 100
        assert_eq!(pos, (210, 54));
    }
}
