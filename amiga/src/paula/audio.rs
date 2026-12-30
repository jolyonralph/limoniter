//! One of Paula's sound channels: the manual's state machine of five states. It holds a word ahead of the one it's
//! playing, so a sample's words follow each other with no gap.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
enum State {
    #[default]
    Idle,
    /// Waiting for a sample's first word, then its second.
    First,
    Second,
    /// Playing a word's high byte, then its low one.
    High,
    Low,
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Channel {
    length: u16,
    period: u16,
    volume: u8,
    data: u16,
    state: State,
    /// Words left of the sample.
    left: u16,
    clocks: u16,
    playing: u16,
    /// A word is wanted, and from the sample's start.
    wanted: bool,
    restart: bool,
    /// The sample's last word has come: the interrupt is for when it starts to play.
    finished: bool,
    second: bool,
}

/// What a clock did for the others to know.
#[derive(Clone, Copy, Debug, Default)]
pub struct Step {
    pub interrupt: bool,
    /// A word has started to play, and whether it's the second of a pair.
    pub played: Option<(u16, bool)>,
}

impl Channel {
    pub fn wants(&self) -> Option<bool> {
        self.wanted.then_some(self.restart)
    }

    pub fn sound(&self) -> i16 {
        let byte = match self.state {
            State::High => (self.playing >> 8) as i8,
            State::Low => self.playing as i8,
            _ => return 0,
        };
        i16::from(byte) * i16::from(self.volume)
    }

    /// AUDxLEN, AUDxPER and AUDxVOL, by their place among a channel's registers.
    pub fn write(&mut self, register: u16, data: u16) {
        match register {
            4 => self.length = data,
            6 => self.period = data,
            8 => self.volume = if data & 0x40 != 0 { 64 } else { (data & 0x3F) as u8 },
            _ => {}
        }
    }

    fn play(&mut self, step: &mut Step) {
        self.playing = self.data;
        self.clocks = self.period;
        self.state = State::High;
        step.played = Some((self.data, self.second));
        self.second = !self.second;
    }

    /// A word of the sample has come, by its turn on the bus.
    fn count(&mut self) {
        self.wanted = false;
        self.restart = false;
        if self.left == 1 {
            self.left = self.length;
            self.restart = true;
            self.finished = true;
        } else {
            self.left = self.left.wrapping_sub(1);
        }
    }

    /// `pending` is whether the channel's interrupt hasn't been seen to: with the DMA off that ends the sound.
    #[inline]
    pub fn clock(&mut self, on: bool, came: Option<u16>, pending: bool) -> Step {
        // Most clocks only count, or not even that.
        if came.is_none() {
            match self.state {
                State::High | State::Low if self.clocks != 1 => {
                    self.clocks = self.clocks.wrapping_sub(1);
                    self.wanted &= on;
                    return Step::default();
                }
                State::Idle if !on => {
                    self.wanted = false;
                    return Step::default();
                }
                _ => {}
            }
        }
        self.busy_clock(on, came, pending)
    }

    fn busy_clock(&mut self, on: bool, came: Option<u16>, pending: bool) -> Step {
        let mut step = Step::default();
        let over = match self.state {
            State::High | State::Low => {
                self.clocks = self.clocks.wrapping_sub(1);
                self.clocks == 0
            }
            _ => false,
        };
        match self.state {
            State::Idle if on => {
                self.left = self.length;
                (self.wanted, self.restart) = (true, true);
                (self.finished, self.second) = (false, false);
                self.state = State::First;
            }
            // Words written by the processor, one an interrupt.
            State::Idle => {
                if let Some(word) = came
                    && !pending
                {
                    self.data = word;
                    step.interrupt = true;
                    self.play(&mut step);
                    return step;
                }
            }
            State::First | State::Second if !on => self.state = State::Idle,
            State::First if came.is_some() => {
                self.count();
                // The first interrupt: the registers may be written for the sample after this one.
                step.interrupt = true;
                self.finished = false;
                self.wanted = true;
                self.state = State::Second;
            }
            State::Second if came.is_some() => {
                self.count();
                self.play(&mut step);
            }
            State::High if over => {
                self.clocks = self.period;
                self.state = State::Low;
            }
            State::Low if over => {
                if on || !pending {
                    step.interrupt = !on || std::mem::take(&mut self.finished);
                    self.wanted = on;
                    self.play(&mut step);
                } else {
                    self.state = State::Idle;
                }
            }
            _ => {}
        }
        if let Some(word) = came {
            if on && matches!(self.state, State::High | State::Low) && self.wanted {
                self.count();
            }
            self.data = word;
        }
        if !on {
            self.wanted = false;
        }
        step
    }
}
