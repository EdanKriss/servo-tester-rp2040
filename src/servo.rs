//! Servo model catalog and PWM controller.
//!
//! PWM is configured for a 50 Hz refresh (20 ms period) with a 1 MHz timer
//! tick, so the `compare_a` register value equals the pulse width in
//! microseconds — no scaling required.

use embassy_rp::pwm::{Config as PwmConfig, Pwm};
use fixed::FixedU16;
use fixed::types::extra::U4;
use serde::Serialize;

pub const PWM_DIVIDER: u16 = 125;
pub const PWM_TOP: u16 = 19_999;

#[derive(Copy, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ServoKind {
    Angular { max_deg: u16 },
    Continuous,
}

#[derive(Copy, Clone, Serialize)]
pub struct ServoModel {
    pub name: &'static str,
    pub kind: ServoKind,
    pub min_pulse_us: u16,
    pub max_pulse_us: u16,
    pub refresh_hz: u16,
}

pub const SERVOS: &[ServoModel] = &[
    ServoModel {
        name: "Generic 180\u{00B0} (1-2 ms)",
        kind: ServoKind::Angular { max_deg: 180 },
        min_pulse_us: 1000,
        max_pulse_us: 2000,
        refresh_hz: 50,
    },
    ServoModel {
        name: "SG90",
        kind: ServoKind::Angular { max_deg: 180 },
        min_pulse_us: 500,
        max_pulse_us: 2400,
        refresh_hz: 50,
    },
    ServoModel {
        name: "MG90S",
        kind: ServoKind::Angular { max_deg: 180 },
        min_pulse_us: 1000,
        max_pulse_us: 2000,
        refresh_hz: 50,
    },
    ServoModel {
        name: "MG996R",
        kind: ServoKind::Angular { max_deg: 180 },
        min_pulse_us: 1000,
        max_pulse_us: 2000,
        refresh_hz: 50,
    },
    ServoModel {
        name: "Hitec HS-422",
        kind: ServoKind::Angular { max_deg: 180 },
        min_pulse_us: 900,
        max_pulse_us: 2100,
        refresh_hz: 50,
    },
    ServoModel {
        name: "DS3218 (270\u{00B0})",
        kind: ServoKind::Angular { max_deg: 270 },
        min_pulse_us: 500,
        max_pulse_us: 2500,
        refresh_hz: 50,
    },
    ServoModel {
        name: "FS90R (continuous)",
        kind: ServoKind::Continuous,
        min_pulse_us: 1000,
        max_pulse_us: 2000,
        refresh_hz: 50,
    },
    ServoModel {
        name: "Generic continuous",
        kind: ServoKind::Continuous,
        min_pulse_us: 1000,
        max_pulse_us: 2000,
        refresh_hz: 50,
    },
];

impl ServoModel {
    /// Map a user-supplied value (degrees for angular models, -100..=100 %
    /// for continuous) into a pulse width in microseconds, clamped to the
    /// model's stated range.
    pub fn value_to_pulse_us(&self, value: i16) -> u16 {
        let min = self.min_pulse_us as i32;
        let max = self.max_pulse_us as i32;
        let pulse = match self.kind {
            ServoKind::Angular { max_deg } => {
                let v = value.clamp(0, max_deg as i16) as i32;
                min + (max - min) * v / max_deg as i32
            }
            ServoKind::Continuous => {
                let v = value.clamp(-100, 100) as i32;
                min + (max - min) * (v + 100) / 200
            }
        };
        pulse.clamp(0, u16::MAX as i32) as u16
    }

    /// Neutral / centre value for this model (used by the "Center" button
    /// and as the boot default).
    pub fn neutral_value(&self) -> i16 {
        match self.kind {
            ServoKind::Angular { max_deg } => (max_deg / 2) as i16,
            ServoKind::Continuous => 0,
        }
    }
}

/// Build a PWM config that produces a 50 Hz signal with 1 µs resolution.
pub fn pwm_config(pulse_us: u16) -> PwmConfig {
    let mut c = PwmConfig::default();
    c.divider = FixedU16::<U4>::from_num(PWM_DIVIDER);
    c.top = PWM_TOP;
    c.compare_a = pulse_us;
    c.enable = true;
    c
}

pub struct ServoController {
    pwm: Pwm<'static>,
    pulse_us: u16,
    attached: bool,
}

impl ServoController {
    pub fn new(pwm: Pwm<'static>) -> Self {
        Self { pwm, pulse_us: 0, attached: false }
    }

    /// Set the pulse width directly, in microseconds. A value of 0 lets
    /// the line idle low (servo detached / no holding torque).
    pub fn set_pulse_us(&mut self, us: u16) {
        let us = us.min(PWM_TOP);
        self.pwm.set_config(&pwm_config(us));
        self.pulse_us = us;
        self.attached = us != 0;
    }

    /// Apply a value from the UI using the selected model's mapping.
    pub fn apply(&mut self, model: &ServoModel, value: i16) -> u16 {
        let us = model.value_to_pulse_us(value);
        self.set_pulse_us(us);
        us
    }

    /// Stop driving the PWM line so the servo goes limp. compare_a = 0
    /// holds the output low for the entire period.
    pub fn detach(&mut self) {
        self.set_pulse_us(0);
    }

    pub fn pulse_us(&self) -> u16 { self.pulse_us }
    pub fn attached(&self) -> bool { self.attached }
}
