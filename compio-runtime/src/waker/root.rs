#[cfg(feature = "test-util")]
mod imp {
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        task::{Wake, Waker},
    };

    struct RootWaker {
        inner: Waker,
        woken: AtomicBool,
    }

    impl Wake for RootWaker {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.woken.store(true, Ordering::Release);
            self.inner.wake_by_ref();
        }
    }

    struct RootWakerState {
        active: Option<Arc<RootWaker>>,
        cached: Option<(Arc<RootWaker>, Waker)>,
    }

    #[derive(Clone)]
    pub(crate) struct RootWakerSlot(Rc<RefCell<RootWakerState>>);

    impl RootWakerSlot {
        pub(crate) fn new() -> Self {
            Self(Rc::new(RefCell::new(RootWakerState {
                active: None,
                cached: None,
            })))
        }

        pub(crate) fn enter(&self, make_waker: impl FnOnce() -> Waker) -> RootWakerGuard<'_> {
            let mut state = self.0.borrow_mut();
            let (root, waker) = match state.cached.take() {
                Some(pair) => {
                    pair.0.woken.store(false, Ordering::Release);
                    pair
                }
                None => {
                    let root = Arc::new(RootWaker {
                        inner: make_waker(),
                        woken: AtomicBool::new(false),
                    });
                    let waker = Waker::from(root.clone());
                    (root, waker)
                }
            };
            let prev = state.active.replace(root.clone());
            RootWakerGuard {
                slot: &self.0,
                prev,
                root: Some(root),
                waker: Some(waker),
            }
        }

        pub(crate) fn is_woken(&self) -> bool {
            self.0
                .borrow()
                .active
                .as_ref()
                .is_some_and(|root| root.woken.load(Ordering::Acquire))
        }
    }

    pub(crate) struct RootWakerGuard<'a> {
        slot: &'a RefCell<RootWakerState>,
        prev: Option<Arc<RootWaker>>,
        root: Option<Arc<RootWaker>>,
        waker: Option<Waker>,
    }

    impl RootWakerGuard<'_> {
        pub(crate) fn waker(&self) -> &Waker {
            self.waker.as_ref().unwrap()
        }

        pub(crate) fn clear(&self) {
            self.root
                .as_ref()
                .unwrap()
                .woken
                .store(false, Ordering::Release);
        }

        pub(crate) fn take_woken(&self) -> bool {
            self.root
                .as_ref()
                .unwrap()
                .woken
                .swap(false, Ordering::AcqRel)
        }
    }

    impl Drop for RootWakerGuard<'_> {
        fn drop(&mut self) {
            let mut state = self.slot.borrow_mut();
            state.active = self.prev.take();
            if state.cached.is_none()
                && let (Some(root), Some(waker)) = (self.root.take(), self.waker.take())
            {
                state.cached = Some((root, waker));
            }
        }
    }
}

#[cfg(not(feature = "test-util"))]
mod imp {
    use std::{marker::PhantomData, task::Waker};

    #[derive(Clone)]
    pub(crate) struct RootWakerSlot;

    impl RootWakerSlot {
        pub(crate) fn new() -> Self {
            Self
        }

        pub(crate) fn enter(&self, make_waker: impl FnOnce() -> Waker) -> RootWakerGuard<'_> {
            RootWakerGuard {
                waker: make_waker(),
                _marker: PhantomData,
            }
        }
    }

    pub(crate) struct RootWakerGuard<'a> {
        waker: Waker,
        _marker: PhantomData<&'a ()>,
    }

    impl RootWakerGuard<'_> {
        pub(crate) fn waker(&self) -> &Waker {
            &self.waker
        }

        pub(crate) fn clear(&self) {}

        pub(crate) fn take_woken(&self) -> bool {
            false
        }
    }
}

pub(crate) use imp::RootWakerSlot;
