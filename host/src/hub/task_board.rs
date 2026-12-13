//! The task board's switches (docs/features/task-board.md): the board itself, off until the user turns it on, and its
//! Ideas pass, which starts a bot's top idea while the bot has nothing else to do.

use super::Hub;
use anyhow::Result;

/// The `kv` key of the board's switch: "1" when on.
const TASK_BOARD: &str = "taskBoard";
/// The `kv` key of the Ideas pass's switch: "1" when on.
const BOARD_IDEAS: &str = "taskBoardIdeas";

impl Hub {
    /// Whether the task board is on: off, its methods are refused, its tools absent and nothing of it goes out.
    pub fn task_board(&self) -> bool {
        self.switch(TASK_BOARD)
    }

    /// Apps connected now hear it as a `taskBoard` event, the others in their next `hello`.
    pub fn set_task_board(&self, on: bool) -> Result<()> {
        self.set_switch(TASK_BOARD, "taskBoard", on)
    }

    /// Whether an idle bot takes up its top idea: only while the board is on.
    pub fn board_ideas(&self) -> bool {
        self.task_board() && self.switch(BOARD_IDEAS)
    }

    pub fn set_board_ideas(&self, on: bool) -> Result<()> {
        self.set_switch(BOARD_IDEAS, "taskBoardIdeas", on)
    }
}
