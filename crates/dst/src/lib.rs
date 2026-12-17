#![doc = include_str!("../README.md")]

mod disk;
pub use disk::{DiskFaults, DiskState, File, SimDisk};

mod network;
pub use network::{SimClock, SimNetwork};

mod runner;
pub use runner::{Args, Outcome, USAGE};

mod simulation;
pub use simulation::{Options, Report, Simulation};

mod web;
pub use web::{Dates, Format, Guids, Page, Post, Profile, SIM_EPOCH, SimWeb};
