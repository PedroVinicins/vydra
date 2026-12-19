//! Máquina de estados dos downloads.
//!
//! O estado é persistido como texto no SQLite. Este módulo centraliza a
//! interpretação, as transições permitidas e a classificação dos estados para
//! que o host, o worker e a recuperação automática usem exatamente as mesmas
//! regras.

/// Estados possíveis de um download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    /// Criado, aguardando uma vaga de execução.
    Queued,
    /// Worker iniciado; resolvendo binários, pasta e arquivos temporários.
    Preparing,
    /// Transferência em andamento.
    Downloading,
    /// Transferência terminou; merge/conversão em curso.
    Processing,
    /// Pausado pelo usuário; arquivos temporários preservados.
    Paused,
    /// Interrompido inesperadamente; pode haver arquivo temporário retomável.
    Interrupted,
    /// Worker iniciado para continuar de onde parou.
    Resuming,
    /// Concluído e verificado no disco.
    Completed,
    /// Falha definitiva; não é retomado automaticamente.
    Failed,
    /// Cancelado pelo usuário; nunca é recuperado automaticamente.
    Cancelled,
    /// Não há arquivo temporário utilizável; é preciso começar de novo.
    RestartRequired,
}

impl DownloadState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Preparing => "preparing",
            Self::Downloading => "downloading",
            Self::Processing => "processing",
            Self::Paused => "paused",
            Self::Interrupted => "interrupted",
            Self::Resuming => "resuming",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::RestartRequired => "restart_required",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "queued" => Self::Queued,
            "preparing" => Self::Preparing,
            "downloading" => Self::Downloading,
            "processing" => Self::Processing,
            "paused" => Self::Paused,
            "interrupted" => Self::Interrupted,
            "resuming" => Self::Resuming,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "restart_required" => Self::RestartRequired,
            _ => return None,
        })
    }

    /// Estados que indicam um processo/worker em execução ou prestes a rodar.
    pub fn is_running(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Preparing | Self::Downloading | Self::Processing | Self::Resuming
        )
    }

    /// Estados que exigem ação do usuário e possuem arquivos potencialmente
    /// retomáveis.
    #[allow(dead_code)]
    pub fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::Paused | Self::Interrupted | Self::RestartRequired
        )
    }

    /// Estados finais. Um estado final nunca é recuperado automaticamente.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }

    /// Pode ser continuado de onde parou (sem apagar arquivos temporários).
    pub fn can_resume(self) -> bool {
        matches!(self, Self::Paused | Self::Interrupted)
    }
}

impl std::fmt::Display for DownloadState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Transições automáticas permitidas (sem intervenção explícita do usuário).
///
/// Reiniciar um download cancelado, falho ou irrecuperável é uma ação
/// **explícita** (`RESTART_DOWNLOAD`) e por isso usa uma lista separada em
/// [`can_user_restart`]. A recuperação automática nunca usa essa lista, o que
/// garante que downloads cancelados não sejam ressuscitados.
pub fn can_transition(from: DownloadState, to: DownloadState) -> bool {
    use DownloadState::*;
    if from == to {
        return true;
    }
    match from {
        Queued => matches!(
            to,
            Preparing | Paused | Interrupted | Cancelled | RestartRequired
        ),
        Preparing => matches!(
            to,
            Downloading | Processing | Paused | Interrupted | Cancelled | Failed | RestartRequired
        ),
        Downloading => matches!(
            to,
            Processing | Completed | Paused | Interrupted | Cancelled | Failed | RestartRequired
        ),
        Processing => matches!(
            to,
            Completed | Paused | Interrupted | Cancelled | Failed | RestartRequired
        ),
        Resuming => matches!(
            to,
            Preparing
                | Downloading
                | Processing
                | Completed
                | Paused
                | Interrupted
                | Cancelled
                | Failed
                | RestartRequired
        ),
        Paused => matches!(to, Resuming | Interrupted | Cancelled | RestartRequired),
        Interrupted => matches!(to, Resuming | Paused | Cancelled | RestartRequired),
        RestartRequired => matches!(to, Cancelled | Interrupted),
        Completed | Failed | Cancelled => false,
    }
}

/// Ações explícitas do usuário que podem partir de estados finais.
#[allow(dead_code)]
pub fn can_user_restart(state: DownloadState) -> bool {
    matches!(
        state,
        DownloadState::Paused
            | DownloadState::Interrupted
            | DownloadState::RestartRequired
            | DownloadState::Failed
            | DownloadState::Cancelled
    )
}

#[allow(dead_code)]
pub fn can_user_resume(state: DownloadState, resume_supported: bool) -> bool {
    state.can_resume() && resume_supported
}

/// Estados que impedem um segundo download idêntico.
pub const LIVE_STATES: &[DownloadState] = &[
    DownloadState::Queued,
    DownloadState::Preparing,
    DownloadState::Downloading,
    DownloadState::Processing,
    DownloadState::Resuming,
    DownloadState::Paused,
    DownloadState::Interrupted,
    DownloadState::RestartRequired,
];

pub fn state_list(states: &[DownloadState]) -> Vec<&'static str> {
    states.iter().map(|state| state.as_str()).collect()
}

pub fn parse_lenient(value: &str) -> DownloadState {
    DownloadState::parse(value).unwrap_or(DownloadState::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_all_states() {
        for state in [
            DownloadState::Queued,
            DownloadState::Preparing,
            DownloadState::Downloading,
            DownloadState::Processing,
            DownloadState::Paused,
            DownloadState::Interrupted,
            DownloadState::Resuming,
            DownloadState::Completed,
            DownloadState::Failed,
            DownloadState::Cancelled,
            DownloadState::RestartRequired,
        ] {
            assert_eq!(DownloadState::parse(state.as_str()), Some(state));
        }
        assert_eq!(DownloadState::parse("desconhecido"), None);
    }

    #[test]
    fn classifies_states() {
        assert!(DownloadState::Downloading.is_running());
        assert!(!DownloadState::Paused.is_running());
        assert!(DownloadState::Paused.needs_attention());
        assert!(DownloadState::Interrupted.needs_attention());
        assert!(DownloadState::RestartRequired.needs_attention());
        assert!(DownloadState::Completed.is_terminal());
        assert!(DownloadState::Cancelled.is_terminal());
        assert!(DownloadState::Failed.is_terminal());
        assert!(DownloadState::Interrupted.can_resume());
        assert!(!DownloadState::Cancelled.can_resume());
        assert!(!DownloadState::RestartRequired.can_resume());
    }

    #[test]
    fn lifecycle_transitions_are_allowed() {
        use DownloadState::*;
        let chain = [
            (Queued, Preparing),
            (Preparing, Downloading),
            (Downloading, Processing),
            (Processing, Completed),
        ];
        for (from, to) in chain {
            assert!(can_transition(from, to), "{from} -> {to}");
        }
    }

    #[test]
    fn interruption_and_resume_transitions_are_allowed() {
        use DownloadState::*;
        assert!(can_transition(Downloading, Interrupted));
        assert!(can_transition(Interrupted, Resuming));
        assert!(can_transition(Resuming, Downloading));
        assert!(can_transition(Downloading, Paused));
        assert!(can_transition(Paused, Resuming));
        assert!(can_transition(Interrupted, RestartRequired));
    }

    #[test]
    fn terminal_states_never_transition_automatically() {
        use DownloadState::*;
        for from in [Completed, Failed, Cancelled] {
            for to in [
                Queued,
                Preparing,
                Downloading,
                Processing,
                Paused,
                Interrupted,
                Resuming,
                Completed,
                Failed,
                Cancelled,
                RestartRequired,
            ] {
                if from != to {
                    assert!(!can_transition(from, to), "{from} -> {to}");
                }
            }
        }
    }

    #[test]
    fn cancelled_download_cannot_be_resumed() {
        assert!(!can_user_resume(DownloadState::Cancelled, true));
        assert!(!can_user_resume(DownloadState::Failed, true));
        assert!(can_user_resume(DownloadState::Interrupted, true));
        assert!(!can_user_resume(DownloadState::Interrupted, false));
        assert!(can_user_restart(DownloadState::Cancelled));
        assert!(can_user_restart(DownloadState::Failed));
    }
}
