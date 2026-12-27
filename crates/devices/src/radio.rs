// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The switch of a radio, the same one Windows' own quick settings turn. It needs no location consent.
use std::{thread::sleep, time::{Duration, Instant}};

use windows::{
    Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    Foundation::TypedEventHandler,
    core::{Error, Result},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Power {
    /// No such radio in this PC.
    #[default]
    Absent,
    Off,
    On,
    /// Off by a switch on the case, the firmware or a policy: it can't be turned on from here.
    Blocked,
}

/// Windows' word for an order that is under way.
const STARTED: i32 = 0;

pub struct Switch { radio: Radio, token: i64 }

impl Switch {
    /// `changed` is called from a thread of Windows when it is switched, by anyone.
    pub fn find(kind: RadioKind, changed: impl Fn() + Send + 'static) -> Option<Switch> {
        let radio = Radio::GetRadiosAsync().ok()?.join().ok()?.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind))?;
        let token = radio.StateChanged(&TypedEventHandler::new(move |_, _| { changed(); Ok(()) })).ok()?;
        Some(Switch { radio, token })
    }

    pub fn power(&self) -> Power {
        match self.radio.State() { Ok(RadioState::On) => Power::On, Ok(RadioState::Disabled) => Power::Blocked, _ => Power::Off }
    }

    /// Waits until it is done, no longer than `patience`, and looks: some drivers take the order, answer that all is
    /// well, and stay as they were. Windows itself waits ten seconds for those.
    pub fn set(&self, on: bool, patience: Duration) -> Result<()> {
        if on && self.power() == Power::On { return Ok(()); }
        let end = Instant::now() + patience;
        let allowed = |status: RadioAccessStatus| if status == RadioAccessStatus::Allowed { Ok(()) } else { Err(Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED)) };
        allowed(Radio::RequestAccessAsync()?.join()?)?;
        let order = self.radio.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?;
        let (mut done, mut late) = (false, end);
        loop {
            if !done && order.Status()?.0 != STARTED { allowed(order.GetResults()?)?; done = true; late = Instant::now() + Duration::from_secs(2); }
            // Done is what is seen to be done.
            if done && (self.power() == Power::On) == on { return Ok(()); }
            if Instant::now() > if done { late } else { end } { return Err(Error::from_hresult(windows::Win32::Foundation::E_FAIL)); }
            sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Switch { fn drop(&mut self) { let _ = self.radio.RemoveStateChanged(self.token); } }

pub fn power(switch: &Option<Switch>) -> Power { switch.as_ref().map_or(Power::Absent, Switch::power) }
