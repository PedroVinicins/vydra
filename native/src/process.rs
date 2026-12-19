//! Execução de processos externos com captura de saída e timeout.
//!
//! Nunca usamos shell: os argumentos são passados separadamente e o binário é
//! sempre resolvido pela configuração/detecção do host.

use std::io::Read;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct CommandOutput {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.status.success()
    }

    pub fn last_error_line(&self) -> Option<String> {
        let mut lines: Vec<&str> = self
            .stderr
            .lines()
            .chain(self.stdout.lines())
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        while let Some(line) = lines.pop() {
            if line.starts_with("ERROR:") || line.contains("error") || line.contains("Error") {
                return Some(line.to_string());
            }
        }
        lines.last().map(|line| line.to_string())
    }
}

/// Executa o comando, capturando stdout/stderr em threads para evitar
/// deadlock quando a saída excede o buffer do pipe.
pub fn run_with_timeout(mut command: Command, timeout: Duration) -> Result<CommandOutput, String> {
    command.stdin(Stdio::null());
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());

    let mut child = command
        .spawn()
        .map_err(|e| format!("Não foi possível executar o processo: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stdout_handle = stdout.map(|mut stream| {
        std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stream.read_to_end(&mut buffer);
            buffer
        })
    });
    let stderr_handle = stderr.map(|mut stream| {
        std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stream.read_to_end(&mut buffer);
            buffer
        })
    });

    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() > timeout {
                    timed_out = true;
                    let _ = child.kill();
                    break child
                        .wait()
                        .map_err(|e| format!("Falha ao encerrar processo: {e}"))?;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("Falha ao aguardar processo: {e}")),
        }
    };

    let stdout_bytes = stdout_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();

    if timed_out {
        return Err(format!(
            "O processo excedeu o tempo limite de {} segundos.",
            timeout.as_secs()
        ));
    }

    Ok(CommandOutput {
        status,
        stdout: String::from_utf8_lossy(&stdout_bytes).to_string(),
        stderr: String::from_utf8_lossy(&stderr_bytes).to_string(),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn captures_stdout_and_stderr() {
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg("echo saida; echo erro >&2; exit 0");
        let output = run_with_timeout(command, Duration::from_secs(5)).unwrap();
        assert!(output.success());
        assert!(output.stdout.contains("saida"));
        assert!(output.stderr.contains("erro"));
    }

    #[test]
    fn reports_non_zero_exit() {
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg("echo 'ERROR: falhou' >&2; exit 2");
        let output = run_with_timeout(command, Duration::from_secs(5)).unwrap();
        assert!(!output.success());
        assert!(output.last_error_line().unwrap().contains("ERROR: falhou"));
    }

    #[test]
    fn kills_process_on_timeout() {
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg("sleep 5");
        let error = run_with_timeout(command, Duration::from_millis(100)).unwrap_err();
        assert!(error.contains("tempo limite"));
    }

    #[test]
    fn handles_large_output_without_deadlock() {
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg("yes abcdefghij | head -n 20000");
        let output = run_with_timeout(command, Duration::from_secs(10)).unwrap();
        assert!(output.stdout.len() > 100_000);
    }
}
