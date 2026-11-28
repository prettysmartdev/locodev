use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
thread_local! { static TOKEN: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) }; }
pub fn cancelled() -> bool {
    TOKEN.with(|t| {
        t.borrow()
            .as_ref()
            .is_some_and(|t| t.load(Ordering::Relaxed))
    })
}
pub fn owned() -> bool {
    TOKEN.with(|t| t.borrow().is_some())
}
pub fn scope<T>(token: Arc<AtomicBool>, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<Arc<AtomicBool>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TOKEN.with(|t| *t.borrow_mut() = self.0.clone());
        }
    }
    let _restore = Restore(TOKEN.with(|t| t.replace(Some(token))));
    work()
}
