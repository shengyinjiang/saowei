//! 扫尾的内核：读规则、扫描、清理、暂存和恢复。命令行和界面都只调用这里。

pub mod access;
pub mod admin;
pub mod advise;
pub mod apps;
pub mod auto;
pub mod clean;
pub mod env;
pub mod fsx;
pub mod history;
pub mod i18n;
pub mod inuse;
pub mod keep;
pub mod log;
pub mod quarantine;
pub mod rescue;
pub mod rules;
pub mod safety;
pub mod scan;
pub mod update;
pub mod usage;
pub mod workspace;
pub mod worktree;

pub use env::Env;
