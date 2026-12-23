//! HTTP 适配层。router 统一挂载各业务路由，路径和鉴权策略在此层维护。

pub(crate) mod accounts;
pub(crate) mod autopilot;
pub(crate) mod books;
pub(crate) mod cast;
pub(crate) mod chapters;
pub(crate) mod projects;
pub(crate) mod prompts;
pub(crate) mod router;
pub(crate) mod story;
pub(crate) mod system;
pub(crate) mod workflows;
