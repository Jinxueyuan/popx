// popx AI 冒烟测试用 mock OpenAI 兼容服务。
// 用法：node test/mock-ai-server.js（监听 127.0.0.1:18777，请求记录写入 mock-requests.log）
const http = require("http");
const fs = require("fs");

const log = [];
http
  .createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      log.push({ t: Date.now(), url: req.url, body: body.slice(0, 500) });
      fs.writeFileSync(__dirname + "/mock-requests.log", JSON.stringify(log, null, 2));
      res.setHeader("Content-Type", "application/json");
      res.end(JSON.stringify({ choices: [{ message: { content: "这是模拟 AI 返回的结果文本" } }] }));
    });
  })
  .listen(18777, "127.0.0.1", () => console.log("mock ai on 18777"));
