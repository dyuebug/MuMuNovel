//! 通用任务的活动名额包含等待、执行和等待接管的任务。
use super::types::TaskRecord;
use serde::Serialize;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    OnceLock,
};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Limits {
    pub instances: usize,
    pub require_revision: bool,
    pub batch_global: usize,
    pub batch_user: usize,
    pub batch_project: usize,
    pub global: usize,
    pub user: usize,
    pub project: usize,
    pub model: usize,
    pub provider: usize,
    pub queue: usize,
    pub wait_seconds: usize,
}

static LIMITS: OnceLock<Limits> = OnceLock::new();
static REJECTIONS: AtomicU64 = AtomicU64::new(0);

impl Default for Limits {
    fn default() -> Self {
        Self {
            instances: 1,
            require_revision: false,
            batch_global: 12,
            batch_user: 4,
            batch_project: 2,
            global: 32,
            user: 8,
            project: 6,
            model: 24,
            provider: 24,
            queue: 200,
            wait_seconds: 60,
        }
    }
}

fn limit(name: &'static str, default: usize) -> Result<usize, &'static str> {
    match std::env::var(name) {
        Ok(raw) => raw
            .parse()
            .ok()
            .filter(|n| (1..=10000).contains(n))
            .ok_or(name),
        Err(std::env::VarError::NotPresent) => Ok(default),
        Err(_) => Err(name),
    }
}

pub fn configure() -> Result<(), &'static str> {
    let d = Limits::default();
    let values = Limits {
        instances: limit("DATABASE_INSTANCE_COUNT", d.instances)?,
        require_revision: match std::env::var("CHAPTER_REQUIRE_REVISION").as_deref() {
            Ok("true") => true,
            Ok("false") | Err(std::env::VarError::NotPresent) => false,
            _ => return Err("CHAPTER_REQUIRE_REVISION"),
        },
        batch_global: limit("BATCH_MAX_ACTIVE", d.batch_global)?,
        batch_user: limit("BATCH_MAX_PER_USER", d.batch_user)?,
        batch_project: limit("BATCH_MAX_PER_PROJECT", d.batch_project)?,
        global: limit("TASK_MAX_ACTIVE", d.global)?,
        user: limit("TASK_MAX_PER_USER", d.user)?,
        project: limit("TASK_MAX_PER_PROJECT", d.project)?,
        model: limit("AI_MAX_IN_FLIGHT", d.model)?,
        provider: limit("AI_MAX_PER_PROVIDER", d.provider)?,
        queue: limit("AI_MAX_WAITING", d.queue)?,
        wait_seconds: limit("AI_WAIT_SECONDS", d.wait_seconds)?,
    };
    LIMITS.set(values).map_err(|_| "already configured")
}

pub fn limits() -> &'static Limits {
    LIMITS.get_or_init(Limits::default)
}

pub fn rejections() -> u64 {
    REJECTIONS.load(Ordering::Relaxed)
}

pub fn rejected(scope: &'static str) -> serde_json::Value {
    serde_json::json!({"success":false,"code":"task_capacity_exceeded","scope":scope,
        "message":"后台任务已达上限，请等待任务完成后重试"})
}

#[derive(Default)]
pub struct Usage {
    pub global: usize,
    pub user: usize,
    pub project: usize,
}

impl Usage {
    pub fn local<'a>(tasks: impl Iterator<Item = &'a TaskRecord>, request: &TaskRecord) -> Self {
        let mut used = Self::default();
        for t in tasks.filter(|t| t.status.is_active()) {
            used.global += 1;
            if t.user_id == request.user_id {
                used.user += 1;
                if t.project_id == request.project_id {
                    used.project += 1;
                }
            }
        }
        used
    }

    pub fn exceeded(&self, limits: &Limits, project: &str) -> Option<&'static str> {
        let scope = if self.global >= limits.global {
            "global"
        } else if self.user >= limits.user {
            "user"
        } else if !project.trim().is_empty() && self.project >= limits.project {
            "project"
        } else {
            return None;
        };
        REJECTIONS.fetch_add(1, Ordering::Relaxed);
        Some(scope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scopes_and_projectless_work() {
        let l = Limits {
            global: 4,
            user: 3,
            project: 1,
            ..Default::default()
        };
        let mut u = Usage {
            global: 1,
            user: 1,
            project: 1,
        };
        assert_eq!(u.exceeded(&l, "p"), Some("project"));
        assert_eq!(u.exceeded(&l, ""), None);
        u.user = 3;
        u.global = 3;
        assert_eq!(u.exceeded(&l, "p"), Some("user"));
        u.global = 4;
        assert_eq!(u.exceeded(&l, "p"), Some("global"));
    }
}
