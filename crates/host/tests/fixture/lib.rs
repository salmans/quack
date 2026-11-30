/// A temperature in degrees Celsius.
pub struct Celsius(f64);

impl Celsius {
    pub fn new(degrees: f64) -> Self {
        Self(degrees)
    }
}

impl From<Celsius> for f64 {
    fn from(celsius: Celsius) -> Self {
        celsius.0
    }
}

impl std::fmt::Display for Celsius {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} °C", self.0)
    }
}

pub fn warmer(a: f64, b: f64) -> f64 {
    if a > b { a } else { b }
}
