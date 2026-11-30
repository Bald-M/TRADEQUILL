use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(crate) const PDF_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT_BYTES: usize = 500_000 * 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgePage {
    pub page: i64,
    pub text: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct PdfWorkerOutput {
    pub pages: Vec<KnowledgePage>,
    pub error: Option<String>,
}

/// Supervise the same stdin/stdout protocol for the app worker and fault fixtures.
/// The command is supplied by Rust callers only, never by frontend IPC.
pub(crate) fn parse(
    mut command: Command,
    bytes: Vec<u8>,
    timeout: Duration,
) -> Result<Vec<KnowledgePage>, String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法启动 PDF 解析，请重试。")?;
    let mut stdin = child.stdin.take().ok_or("无法连接 PDF 解析器。")?;
    let stdout = child.stdout.take().ok_or("无法读取 PDF 提取预览。")?;
    let writer = thread::spawn(move || stdin.write_all(&bytes));
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        stdout
            .take((MAX_OUTPUT_BYTES + 1) as u64)
            .read_to_end(&mut output)
            .map(|_| output)
    });
    let start = Instant::now();
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    Ok(())
                } else {
                    Err("PDF 解析器退出，请换用其他资料。")
                }
            }
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                break Err("PDF 解析超过 10 秒，已停止；请减少页数或改用文本。");
            }
            Err(_) => {
                let _ = child.kill();
                break Err("无法取得 PDF 解析结果。");
            }
        }
    };
    let _ = child.wait();
    let _ = writer.join();
    let output = reader
        .join()
        .map_err(|_| "无法读取 PDF 提取结果。")?
        .map_err(|_| "无法读取 PDF 提取结果。")?;
    result?;
    if output.len() > MAX_OUTPUT_BYTES {
        return Err("PDF 提取内容过大，已停止。".into());
    }
    let output: PdfWorkerOutput =
        serde_json::from_slice(&output).map_err(|_| "PDF 返回的提取结果无效。")?;
    if let Some(error) = output.error {
        return Err(error);
    }
    if output.pages.is_empty() {
        return Err("PDF 返回的提取结果无效。".into());
    }
    Ok(output.pages)
}
