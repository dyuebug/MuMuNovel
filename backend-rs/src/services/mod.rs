//! 业务用例按领域组织。跨领域调用通过明确的模块路径进入，数据库事务由写入方持有。

pub(crate) mod accounts;
pub(crate) mod autopilot;
pub(crate) mod books;
pub(crate) mod cast;
pub(crate) mod chapters;
pub(crate) mod generation;
pub(crate) mod novel_autopilot;
pub(crate) mod projects;
pub(crate) mod prompts;
pub(crate) mod story;
pub(crate) mod system;
pub(crate) mod wizard;
pub(crate) mod workflows;
