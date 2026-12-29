//! `lulu-ai`：AI 那头按 MCP 说话（标准输入输出，一行一句），游戏那头连着正在玩的游戏或者自己开的世界。
//! 新旧两代写法都认：新的每句都带着版本，没有开场；旧的先 initialize。
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use engine::host::link::Call;
use serde_json::{json, Value};

use super::{room, tools, Reply, DOOR};

/// 认得的版本，新的在前
const NEW: &[&str] = &["2026-07-28"];
const OLD: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// 清单多久以内不用再问（毫秒）
const FRESH: u64 = 60_000;
/// 自己的世界最多等多久打开
const OPEN: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Which {
    Live,
    Own,
}
/// 游戏那头
struct Far {
    call: Option<(Which, Call)>,
    child: Option<Child>,
    /// 点名要用的那个；没点名就先找正在玩的
    want: Option<Which>,
}
impl Drop for Far {
    fn drop(&mut self) {
        self.call = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
fn own_door() -> PathBuf {
    Path::new(room::ROOM).join(DOOR)
}
impl Far {
    fn open(&mut self, w: Which) -> Result<Call, String> {
        if w == Which::Live {
            return Call::dial(DOOR.as_ref()).ok_or("没有开着的游戏。让玩家打开 lulu.exe，或者用 world 换到 own".into());
        }
        if let Some(c) = Call::dial(&own_door()) {
            return Ok(c);
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(format!("lulu{}", std::env::consts::EXE_SUFFIX));
        // 它说的话不能混进我们的标准输出
        let c = Command::new(&exe).arg("--room").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        let child = self.child.insert(c.map_err(|e| format!("打不开 {}：{e}", exe.display()))?);
        let t = Instant::now();
        while t.elapsed() < OPEN {
            if let Some(c) = Call::dial(&own_door()) {
                return Ok(c);
            }
            if let Ok(Some(s)) = child.try_wait() {
                return Err(format!("不带窗口的世界没开起来（{s}），原因见 lulu-error.log"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("不带窗口的世界两分钟还没打开".into())
    }
    /// 接上。没点名时，有人在玩就用那个，不然用自己的
    fn link(&mut self) -> Result<&mut Call, String> {
        if self.call.is_none() {
            let (w, c) = match self.want {
                Some(w) => (w, self.open(w)?),
                None => match self.open(Which::Live) {
                    Ok(c) => (Which::Live, c),
                    Err(_) => (Which::Own, self.open(Which::Own)?),
                },
            };
            self.call = Some((w, c));
        }
        Ok(&mut self.call.as_mut().unwrap().1)
    }
    fn ask(&mut self, tool: &str, args: &Value) -> Reply {
        let bad = |s: String| Reply { text: s, image: None, bad: true };
        let text = json!({ "tool": tool, "args": args }).to_string();
        // 先接的是自己的世界，后来玩家打开了游戏：问情况的时候换过去
        if tool == "health" && self.want.is_none() && matches!(self.call, Some((Which::Own, _))) {
            if let Ok(c) = self.open(Which::Live) {
                self.call = Some((Which::Live, c));
            }
        }
        let c = match self.link() {
            Ok(c) => c,
            Err(e) => return bad(e),
        };
        match c.ask(&text) {
            Ok(s) => Reply::read(&s),
            Err(_) => {
                self.call = None;
                // 只看不动的，重新连上再问一次就是
                if ["health", "look", "picture", "catalog", "tools"].contains(&tool) {
                    if let Some(s) = self.link().ok().and_then(|c| c.ask(&text).ok()) {
                        return Reply::read(&s);
                    }
                    self.call = None;
                }
                bad("游戏那头断开了（可能关掉或者换了新版），这一步不知道做没做完。再叫一次会重新连上，先用 health 看看".into())
            }
        }
    }
    fn world(&mut self, a: &Value) -> Reply {
        let want = match a["use"].as_str() {
            Some("live") => Some(Which::Live),
            Some("own") => Some(Which::Own),
            _ => None,
        };
        if let Some(w) = want.filter(|w| self.call.as_ref().map(|c| c.0) != Some(*w)) {
            // 先接上新的，再放掉旧的
            match self.open(w) {
                Ok(c) => (self.call, self.want) = (Some((w, c)), Some(w)),
                Err(e) => return Reply { text: e, image: None, bad: true },
            }
        }
        self.ask("health", &json!({}))
    }
}
fn info() -> Value {
    json!({ "name": "lulu", "title": "灰湾岛", "version": env!("CARGO_PKG_VERSION") })
}
/// 回一句话；不用回的是 None
fn answer(far: &mut Far, line: &str) -> Option<Value> {
    let fail = |id: &Value, code: i32, msg: &str, data: Value| {
        let mut e = json!({ "code": code, "message": msg });
        if !data.is_null() {
            e["data"] = data;
        }
        Some(json!({ "jsonrpc": "2.0", "id": id, "error": e }))
    };
    let Ok(v) = serde_json::from_str::<Value>(line) else { return fail(&Value::Null, -32700, "Parse error", Value::Null) };
    let Some(method) = v["method"].as_str() else {
        // 对方回我们的话：我们不问它，用不着
        return if v.get("result").or(v.get("error")).is_some() { None } else { fail(&v["id"], -32600, "Invalid Request", Value::Null) };
    };
    // 没有编号的是通知，不回
    let id = v.get("id").filter(|i| !i.is_null())?;
    let p = &v["params"];
    let asked = p["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
    if let Some(x) = asked.filter(|x| !NEW.contains(x)) {
        return fail(id, -32022, "Unsupported protocol version", json!({ "supported": NEW, "requested": x }));
    }
    let caps = json!({ "tools": {} });
    let mut r = match method {
        "server/discover" => json!({ "supportedVersions": NEW, "capabilities": caps, "instructions": tools::GUIDE, "ttlMs": FRESH, "cacheScope": "private" }),
        "initialize" => {
            let x = p["protocolVersion"].as_str().filter(|x| OLD.contains(x)).unwrap_or(OLD[0]);
            json!({ "protocolVersion": x, "capabilities": caps, "serverInfo": info(), "instructions": tools::GUIDE })
        }
        "ping" => json!({}),
        "tools/list" => {
            // 游戏可能比这个程序新，连着的话问它有哪些
            let told = far.call.is_some().then(|| far.ask("tools", &json!({}))).filter(|r| !r.bad).and_then(|r| serde_json::from_str::<Value>(&r.text).ok());
            let mut l = told.map(|t| t["tools"].clone()).filter(|t| t.is_array()).unwrap_or_else(tools::list);
            l.as_array_mut().unwrap().insert(0, tools::world());
            json!({ "tools": l, "ttlMs": FRESH, "cacheScope": "private" })
        }
        "tools/call" => {
            let Some(name) = p["name"].as_str() else { return fail(id, -32602, "Invalid params: name", Value::Null) };
            let none = json!({});
            let args = p.get("arguments").unwrap_or(&none);
            let r = if name == "world" { far.world(args) } else { far.ask(name, args) };
            let mut c = vec![json!({ "type": "text", "text": r.text })];
            c.extend(r.image.map(|d| json!({ "type": "image", "data": d, "mimeType": "image/png" })));
            json!({ "content": c, "isError": r.bad })
        }
        _ => return fail(id, -32601, "Method not found", Value::Null),
    };
    if asked.is_some() || method == "server/discover" {
        r["resultType"] = "complete".into();
        r["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": info() });
    }
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": r }))
}
/// 一直说到对方关掉输入
pub fn serve(input: impl BufRead, mut out: impl Write) -> std::io::Result<()> {
    let mut far = Far { call: None, child: None, want: None };
    for l in input.lines() {
        let l = l?;
        if l.trim().is_empty() {
            continue;
        }
        if let Some(r) = answer(&mut far, &l) {
            writeln!(out, "{r}")?;
            out.flush()?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn talk(l: &[Value]) -> Vec<Value> {
        let s: String = l.iter().map(|v| format!("{v}\n")).collect();
        let mut out = vec![];
        serve(s.as_bytes(), &mut out).unwrap();
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
    /// 旧写法：开场、通知、清单。通知不回话
    #[test]
    fn old_clients_shake_hands() {
        let r = talk(&[
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            json!({ "jsonrpc": "2.0", "id": "x", "method": "nope" }),
        ]);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(r[0]["result"].get("resultType"), None);
        assert!(r[1]["result"]["tools"].as_array().unwrap().len() > 8);
        assert_eq!((r[2]["id"].as_str(), r[2]["error"]["code"].as_i64()), (Some("x"), Some(-32601)));
    }
    /// 新写法：没有开场，每句带版本；版本不认得时说认得哪些
    #[test]
    fn new_clients_say_the_version_each_time() {
        let meta = |v: &str| json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": v, "io.modelcontextprotocol/clientCapabilities": {} } });
        let r = talk(&[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": meta(NEW[0]) }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": meta(NEW[0]) }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": meta("1999-01-01") }),
        ]);
        assert_eq!(r[0]["result"]["resultType"], "complete");
        assert_eq!(r[0]["result"]["supportedVersions"][0], NEW[0]);
        assert_eq!((r[1]["result"]["resultType"].as_str(), r[1]["result"]["cacheScope"].as_str()), (Some("complete"), Some("private")));
        assert_eq!(r[2]["error"]["code"], -32022);
    }
}
