//! 让 AI 接上灰湾岛的小程序，由 AI 的客户端启动，见 src/ai/mcp.rs。
//! 它要一直开着，所以和游戏分成两个文件：游戏更新时换得掉 lulu.exe。
fn main() {
    let _ = lulu::home::settle();
    if let Err(e) = lulu::ai::mcp::serve(std::io::stdin().lock(), std::io::stdout().lock()) {
        eprintln!("{e}");
    }
}
