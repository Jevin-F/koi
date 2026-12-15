//! How a session's state is shown: a colored dot and a label.

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use rust_i18n::t;

/// What a session is doing, as far as Koi knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Running a turn.
    Working,
    /// Blocked on the user, for example a permission prompt.
    Waiting,
    /// Finished its turn.
    Idle,
    /// Finished its turn, and the user has not looked since.
    Finished,
    /// Running, with no activity reporting.
    Running,
    /// The agent exited and an interactive shell has taken over.
    Shell,
    Exited,
    /// Exited with a non-zero exit code.
    Failed,
}

impl Status {
    pub fn label(self) -> SharedString {
        match self {
            Self::Working => t!("status.working"),
            Self::Waiting => t!("status.waiting"),
            Self::Idle => t!("status.idle"),
            Self::Finished => t!("status.finished"),
            Self::Running => t!("status.running"),
            Self::Shell => t!("status.shell"),
            Self::Exited => t!("status.exited"),
            Self::Failed => t!("status.failed"),
        }
        .into()
    }

    fn color(self, cx: &App) -> Hsla {
        let theme = cx.theme();
        match self {
            Self::Working | Self::Running => theme.info,
            Self::Waiting => theme.warning,
            Self::Idle | Self::Finished => theme.success,
            Self::Shell => theme.muted_foreground,
            Self::Exited => theme.muted_foreground.opacity(0.4),
            Self::Failed => theme.danger,
        }
    }

    /// Whether an agent is still running in the session.
    fn is_agent(self) -> bool {
        matches!(
            self,
            Self::Working | Self::Waiting | Self::Idle | Self::Finished | Self::Running
        )
    }

    /// How much the status calls for the user, highest first.
    fn urgency(self) -> u8 {
        match self {
            Self::Waiting => 4,
            Self::Finished => 3,
            Self::Working => 2,
            Self::Running => 1,
            _ => 0,
        }
    }

    /// Sums up the sessions of a collapsed project: the most urgent status
    /// among running agents and how many agents run. `None` without agents.
    pub fn summary(statuses: impl IntoIterator<Item = Self>) -> Option<(Self, usize)> {
        let agents: Vec<Self> = statuses.into_iter().filter(|s| s.is_agent()).collect();
        let top = agents.iter().copied().max_by_key(|s| s.urgency())?;
        Some((top, agents.len()))
    }

    /// A small dot in the status color.
    pub fn dot(self, cx: &App) -> Div {
        div().size_2().flex_none().rounded_full().bg(self.color(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::Status;
    use super::Status::*;

    #[test]
    fn summary_ignores_shells_and_exited_sessions() {
        assert_eq!(Status::summary([Shell, Exited, Failed]), None);
        assert_eq!(Status::summary([]), None);
    }

    #[test]
    fn summary_counts_agents_and_picks_the_most_urgent() {
        assert_eq!(Status::summary([Idle, Shell, Working]), Some((Working, 2)));
        assert_eq!(
            Status::summary([Working, Finished, Idle]),
            Some((Finished, 3))
        );
        assert_eq!(
            Status::summary([Finished, Waiting, Running]),
            Some((Waiting, 3))
        );
        assert_eq!(Status::summary([Idle, Idle]), Some((Idle, 2)));
    }
}
