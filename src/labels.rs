//! Turns numbers into the short texts the window shows.

pub fn file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let size = bytes as f64;
    if size < KB {
        format!("{bytes} B")
    } else if size < KB * KB {
        format!("{:.1} KB", size / KB)
    } else if size < KB * KB * KB {
        format!("{:.1} MB", size / (KB * KB))
    } else {
        format!("{:.2} GB", size / (KB * KB * KB))
    }
}

/// Whole percent saved. Negative when the output is larger than the input.
pub fn percent_saved(input: u64, output: u64) -> Option<i64> {
    (input > 0).then(|| ((1.0 - output as f64 / input as f64) * 100.0).round() as i64)
}

pub fn plural(count: usize, noun: &str) -> String {
    format!("{} {noun}{}", grouped(count), if count == 1 { "" } else { "s" })
}

/// 12345 becomes "12,345".
pub fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_counts() {
        assert_eq!(file_size(512), "512 B");
        assert_eq!(file_size(1536), "1.5 KB");
        assert_eq!(file_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(plural(1, "photo"), "1 photo");
        assert_eq!(plural(10_000, "photo"), "10,000 photos");
        assert_eq!(grouped(999), "999");
    }

    #[test]
    fn savings_can_be_negative_or_unknown() {
        assert_eq!(percent_saved(1000, 250), Some(75));
        assert_eq!(percent_saved(1000, 1500), Some(-50));
        assert_eq!(percent_saved(0, 10), None);
    }
}
