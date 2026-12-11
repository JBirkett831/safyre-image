//! One thread that keeps pictures, one save at a time: when saves pile up
//! only the newest is written, and closing waits for it.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Sender, channel},
    thread::JoinHandle,
};

pub use super::store::{Id, Store};
use crate::doc::Doc;

/// One save: the picture as it was, and which layer pixels changed.
pub struct Job {
    pub id: Id,
    pub doc: Doc,
    pub origin: Option<PathBuf>,
    pub versions: HashMap<u64, u64>,
}

enum Msg {
    Job(Job),
    /// Answer once every save sent before this is written.
    Flush(Sender<()>),
}

pub struct Saver {
    tx: Sender<Msg>,
    thread: JoinHandle<()>,
}

impl Saver {
    /// Start the saving thread; `failed` hears about saves that went wrong.
    pub fn start(store: Store, failed: impl Fn(String) + Send + 'static) -> Saver {
        let (tx, rx) = channel::<Msg>();
        let thread = std::thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                // Saves that piled up meanwhile: only the newest counts.
                let (mut job, mut acks) = (None, Vec::new());
                let mut take = |m| match m {
                    Msg::Job(j) => job = Some(j),
                    Msg::Flush(a) => acks.push(a),
                };
                take(first);
                while let Ok(m) = rx.try_recv() {
                    take(m);
                }
                if let Some(job) = job
                    && let Err(e) =
                        store.save_with(&job.id, &job.doc, job.origin.as_deref(), &job.versions)
                {
                    failed(e.to_string());
                }
                for a in acks {
                    let _ = a.send(());
                }
            }
        });
        Saver { tx, thread }
    }

    pub fn send(&self, job: Job) {
        let _ = self.tx.send(Msg::Job(job));
    }

    /// Wait (a while at most) until every save sent so far is written.
    pub fn flush(&self) {
        let (tx, rx) = channel();
        if self.tx.send(Msg::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(20));
        }
    }

    /// Wait for the last save to be written.
    pub fn finish(self) {
        drop(self.tx);
        let _ = self.thread.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Doc, Layer, image::Image};

    fn job(store: &Store, id: &Id, layers: usize) -> Job {
        let mut d = Doc::new(8, 8);
        for _ in 1..layers {
            d.add_layer(Layer::raster("x", Image::new(8, 8)));
        }
        let _ = store;
        Job {
            id: id.clone(),
            doc: d,
            origin: None,
            versions: Default::default(),
        }
    }

    #[test]
    fn flush_waits_for_the_save() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let id = store.create(None);
        let saver = Saver::start(store.clone(), |e| panic!("save failed: {e}"));
        saver.send(job(&store, &id, 3));
        saver.flush();
        assert_eq!(store.load(&id).unwrap().0.layers.len(), 3);
        saver.send(job(&store, &id, 2));
        saver.flush();
        assert_eq!(store.load(&id).unwrap().0.layers.len(), 2);
        saver.finish();
    }

    #[test]
    fn newest_wins_and_finish_waits() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let id = store.create(None);
        let saver = Saver::start(store.clone(), |e| panic!("save failed: {e}"));
        for n in 1..=6 {
            saver.send(job(&store, &id, n));
        }
        saver.finish();
        assert_eq!(store.load(&id).unwrap().0.layers.len(), 6);
    }

    #[test]
    fn failures_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let (tx, rx) = std::sync::mpsc::channel();
        let saver = Saver::start(store.clone(), move |e| {
            let _ = tx.send(e);
        });
        saver.send(Job {
            id: Id("../bad".into()),
            doc: Doc::new(2, 2),
            origin: None,
            versions: Default::default(),
        });
        saver.finish();
        assert!(rx.try_recv().is_ok());
    }
}
