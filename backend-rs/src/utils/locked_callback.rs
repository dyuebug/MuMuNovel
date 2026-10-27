//! 同步回调的共享锁边界，不依赖候选生成的生产适配器或默认装配。

use std::sync::Mutex;

pub(crate) fn with_locked_callback<T, R>(
    callback: &Mutex<T>,
    invoke: impl FnOnce(&mut T) -> R,
) -> R {
    // 保留既有 poison 恢复策略；invoke 返回 Future 时，锁在调用结束后释放，
    // 不随 Future 持有到 await，避免串行化网络请求。
    let mut guard = callback
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    invoke(&mut *guard)
}
