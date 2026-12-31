//! Live traffic from the click to the tape (NET-8). The program is the real one, the helper a script that writes made packets.
//!
//! The programs are real processes, so these tests run in real time. None decides by it: each waits for a state.
#![cfg(unix)]

mod captures;
mod gate;
mod made;
mod panel;
