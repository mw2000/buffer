//! An in-memory disk that implements exactly the [`Disk`] contract, and
//! nothing kinder: failed appends may leave partial writes, unsynced bytes may
//! be lost (keeping any prefix) on crash, and every operation can fail.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use buffer_model::Prng;
use buffer_storage::{Disk, DiskError, FileName};

/// One simulated file.
#[derive(Clone, Debug, Default)]
pub struct File {
    /// Bytes that survive a crash.
    pub durable: Vec<u8>,
    /// Bytes appended since the last sync; a crash keeps a random prefix.
    pub volatile: Vec<u8>,
}

/// Fault rates, in percent per operation.
#[derive(Clone, Copy, Debug)]
pub struct DiskFaults {
    /// An append fails, possibly after writing a prefix.
    pub append: u64,
    /// A sync fails.
    pub sync: u64,
    /// A replace fails, leaving the old content.
    pub replace: u64,
}

/// The simulated disk. Clones are handles to the same disk, which outlives
/// the (simulated) process using it.
#[derive(Clone, Debug)]
pub struct SimDisk(Rc<RefCell<DiskState>>);

/// The files behind a [`SimDisk`], and its luck.
#[derive(Debug)]
pub struct DiskState {
    /// The two library files.
    pub files: BTreeMap<FileName, File>,
    /// Decides faults and what a crash keeps.
    pub rng: Prng,
    /// How often each operation fails.
    pub faults: DiskFaults,
}

impl SimDisk {
    /// An empty disk with these fault rates.
    #[must_use]
    pub fn new(seed: u64, faults: DiskFaults) -> Self {
        Self(Rc::new(RefCell::new(DiskState {
            files: BTreeMap::new(),
            rng: Prng::new(seed),
            faults,
        })))
    }

    /// Changes the fault rates, as the quiet phase does.
    pub fn set_faults(&self, faults: DiskFaults) {
        self.0.borrow_mut().faults = faults;
    }

    /// The process died: each file keeps its durable bytes plus a random
    /// prefix of its unsynced bytes.
    pub fn crash(&self) {
        self.0.borrow_mut().crash();
    }

    /// Total bytes the process can currently see.
    #[must_use]
    pub fn size(&self) -> usize {
        self.0.borrow().files.values().map(|file| file.durable.len() + file.volatile.len()).sum()
    }
}

impl DiskState {
    fn crash(&mut self) {
        for file in self.files.values_mut() {
            let len = u64::try_from(file.volatile.len()).unwrap_or(0);
            let kept = usize::try_from(self.rng.range(0..len + 1)).unwrap_or(0);
            let volatile = core::mem::take(&mut file.volatile);
            file.durable.extend_from_slice(&volatile[..kept]);
        }
    }

    fn fail(&mut self, percent: u64, file: FileName, what: &str) -> Result<(), DiskError> {
        if self.rng.chance(percent) {
            return Err(DiskError {
                file: file.as_str(),
                message: format!("simulated {what} failure"),
            });
        }
        Ok(())
    }
}

impl Disk for SimDisk {
    fn read(&mut self, file: FileName) -> Result<Option<Vec<u8>>, DiskError> {
        Ok(self.0.borrow().read(file))
    }

    fn append(&mut self, file: FileName, bytes: &[u8]) -> Result<(), DiskError> {
        self.0.borrow_mut().append(file, bytes)
    }

    fn sync(&mut self, file: FileName) -> Result<(), DiskError> {
        self.0.borrow_mut().sync(file)
    }

    fn replace(&mut self, file: FileName, bytes: &[u8]) -> Result<(), DiskError> {
        self.0.borrow_mut().replace(file, bytes)
    }
}

impl DiskState {
    fn read(&self, file: FileName) -> Option<Vec<u8>> {
        self.files.get(&file).map(|file| {
            let mut bytes = file.durable.clone();
            bytes.extend_from_slice(&file.volatile);
            bytes
        })
    }

    fn append(&mut self, name: FileName, bytes: &[u8]) -> Result<(), DiskError> {
        if self.rng.chance(self.faults.append) {
            let len = u64::try_from(bytes.len()).unwrap_or(0);
            let written = usize::try_from(self.rng.range(0..len + 1)).unwrap_or(0);
            self.files.entry(name).or_default().volatile.extend_from_slice(&bytes[..written]);
            return Err(DiskError {
                file: name.as_str(),
                message: "simulated short write".to_owned(),
            });
        }
        self.files.entry(name).or_default().volatile.extend_from_slice(bytes);
        Ok(())
    }

    fn sync(&mut self, name: FileName) -> Result<(), DiskError> {
        self.fail(self.faults.sync, name, "sync")?;
        let file = self.files.entry(name).or_default();
        let volatile = core::mem::take(&mut file.volatile);
        file.durable.extend_from_slice(&volatile);
        Ok(())
    }

    fn replace(&mut self, name: FileName, bytes: &[u8]) -> Result<(), DiskError> {
        self.fail(self.faults.replace, name, "replace")?;
        self.files.insert(name, File { durable: bytes.to_vec(), volatile: Vec::new() });
        Ok(())
    }
}
