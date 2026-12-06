//! Communication timeouts.

/// Description of a timeout.
#[derive(Clone, Copy, Debug)]
pub struct TimeoutInfo {
    /// name of the timeout
    pub name: &'static str,
    /// default value in seconds
    pub default: f64,
    /// help text
    pub help: &'static str,
}

/// Communication timeouts in seconds.
///
/// ```
/// let timeouts = secsgem::common::Timeouts::default().t3(60.0);
/// assert_eq!(timeouts.t3, 60.0);
/// assert_eq!(timeouts.t4, 10.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeouts {
    /// Inter-Character Timeout
    pub t1: f64,
    /// Protocol Timeout
    pub t2: f64,
    /// Reply Timeout
    pub t3: f64,
    /// Inter-Block Timeout
    pub t4: f64,
    /// Connect Separation Time
    pub t5: f64,
    /// Control Transaction Timeout
    pub t6: f64,
    /// Not Selected Timeout
    pub t7: f64,
    /// Network Intercharacter Timeout
    pub t8: f64,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            t1: 5.0,
            t2: 100.0,
            t3: 45.0,
            t4: 10.0,
            t5: 10.0,
            t6: 5.0,
            t7: 8.0,
            t8: 5.0,
        }
    }
}

macro_rules! timeout_setter {
    ($($name:ident),*) => {
        $(
            #[doc = concat!("Set the ", stringify!($name), " timeout.")]
            pub fn $name(mut self, value: f64) -> Self {
                self.$name = value;
                self
            }
        )*
    };
}

impl Timeouts {
    timeout_setter!(t1, t2, t3, t4, t5, t6, t7, t8);

    /// Descriptions of all timeouts.
    pub fn timeouts() -> [TimeoutInfo; 8] {
        [
            TimeoutInfo {
                name: "t1",
                default: 5.0,
                help: "Inter-Character Timeout",
            },
            TimeoutInfo {
                name: "t2",
                default: 100.0,
                help: "Protocol Timeout",
            },
            TimeoutInfo {
                name: "t3",
                default: 45.0,
                help: "Reply Timeout",
            },
            TimeoutInfo {
                name: "t4",
                default: 10.0,
                help: "Inter-Block Timeout",
            },
            TimeoutInfo {
                name: "t5",
                default: 10.0,
                help: "Connect Separation Time",
            },
            TimeoutInfo {
                name: "t6",
                default: 5.0,
                help: "Control Transaction Timeout",
            },
            TimeoutInfo {
                name: "t7",
                default: 8.0,
                help: "Not Selected Timeout",
            },
            TimeoutInfo {
                name: "t8",
                default: 5.0,
                help: "Network Intercharacter Timeout",
            },
        ]
    }

    /// Get a timeout by name.
    pub fn get(&self, name: &str) -> Option<f64> {
        Some(match name {
            "t1" => self.t1,
            "t2" => self.t2,
            "t3" => self.t3,
            "t4" => self.t4,
            "t5" => self.t5,
            "t6" => self.t6,
            "t7" => self.t7,
            "t8" => self.t8,
            _ => return None,
        })
    }
}
