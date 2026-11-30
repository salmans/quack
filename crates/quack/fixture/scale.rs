/// The temperature scales a reading may be given in.
pub enum Scale {
    Celsius,
    Fahrenheit,
    Kelvin,
}

/// Parses a scale from its one-letter symbol.
pub fn parse(symbol: &str) -> Scale {
    match symbol.chars().next().unwrap() {
        'C' => Scale::Celsius,
        'F' => Scale::Fahrenheit,
        _ => Scale::Kelvin,
    }
}

/// Converts `value` from one scale to another, through Celsius.
pub fn convert(value: f64, from: Scale, to: Scale) -> f64 {
    let celsius = match from {
        Scale::Celsius => value,
        Scale::Fahrenheit => (value - 32.0) * 5.0 / 9.0,
        Scale::Kelvin => value - 273.15,
    };
    match to {
        Scale::Celsius => celsius,
        Scale::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        Scale::Kelvin => celsius + 273.15,
    }
}
