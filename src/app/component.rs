//! What every feature component returns to `App` (docs/REFACTOR-PLAN.md).

use iced::Task;

/// Result of a component's `update`: work for the component itself
/// (`Task<M>`, mapped by `App`), and what `App` must do beyond it (`E`, the
/// component's own `Event` enum).
#[must_use]
pub struct Update<M, E> {
    pub task: Task<M>,
    pub event: Option<E>,
}

impl<M, E> Update<M, E> {
    pub fn none() -> Self {
        Self::task(Task::none())
    }

    pub fn task(task: Task<M>) -> Self {
        Update { task, event: None }
    }

    pub fn event(event: E) -> Self {
        Update {
            task: Task::none(),
            event: Some(event),
        }
    }
}
