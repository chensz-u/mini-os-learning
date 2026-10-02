use learning_core::{
    checked_user_range, parse_i64, FixedQueue, ParseIntError, QueueError, RangeError,
};

#[test]
fn queue_rejects_zero_capacity() {
    assert_eq!(FixedQueue::<0>::new().err(), Some(QueueError::ZeroCapacity));
}

#[test]
fn new_queue_is_empty() {
    let mut queue = FixedQueue::<3>::new().unwrap();
    assert_eq!(queue.len(), 0);
    assert!(queue.is_empty());
    assert_eq!(queue.pop(), None);
}

#[test]
fn queue_preserves_fifo_order_after_wraparound() {
    let mut queue = FixedQueue::<3>::new().unwrap();
    queue.push(11).unwrap();
    queue.push(22).unwrap();
    queue.push(33).unwrap();
    assert_eq!(queue.pop(), Some(11));
    assert_eq!(queue.pop(), Some(22));
    queue.push(44).unwrap();
    queue.push(55).unwrap();
    assert_eq!(queue.len(), 3);
    assert_eq!(queue.pop(), Some(33));
    assert_eq!(queue.pop(), Some(44));
    assert_eq!(queue.pop(), Some(55));
    assert_eq!(queue.pop(), None);
    assert!(queue.is_empty());
}

#[test]
fn full_queue_does_not_overwrite_items() {
    let mut queue = FixedQueue::<2>::new().unwrap();
    queue.push(i32::MIN).unwrap();
    queue.push(i32::MAX).unwrap();
    assert_eq!(queue.push(99), Err(QueueError::Full));
    assert_eq!(queue.len(), 2);
    assert!(!queue.is_empty());
    assert_eq!(queue.pop(), Some(i32::MIN));
    assert_eq!(queue.pop(), Some(i32::MAX));
}

#[test]
fn single_slot_queue_can_be_reused() {
    let mut queue = FixedQueue::<1>::new().unwrap();
    for value in -2..=2 {
        queue.push(value).unwrap();
        assert_eq!(queue.push(0), Err(QueueError::Full));
        assert_eq!(queue.pop(), Some(value));
        assert_eq!(queue.pop(), None);
    }
}

#[test]
fn parses_signed_decimal_values() {
    for (input, expected) in [("0", 0), ("-0", 0), ("+42", 42), ("-42", -42), ("0007", 7)] {
        assert_eq!(parse_i64(input), Ok(expected));
    }
}

#[test]
fn parses_both_i64_boundaries() {
    assert_eq!(parse_i64("9223372036854775807"), Ok(i64::MAX));
    assert_eq!(parse_i64("-9223372036854775808"), Ok(i64::MIN));
}

#[test]
fn rejects_values_outside_i64() {
    for input in [
        "9223372036854775808",
        "-9223372036854775809",
        "999999999999999999999999999",
    ] {
        assert_eq!(parse_i64(input), Err(ParseIntError::Overflow));
    }
}

#[test]
fn rejects_empty_input() {
    assert_eq!(parse_i64(""), Err(ParseIntError::Empty));
}

#[test]
fn rejects_non_decimal_input() {
    for input in [
        "+", "-", " 1", "1 ", "1.0", "1a", "--1", "0x10", "１２", "一",
    ] {
        assert_eq!(parse_i64(input), Err(ParseIntError::InvalidDigit));
    }
}

#[test]
fn accepts_complete_half_open_user_range() {
    assert_eq!(checked_user_range(100, 100, 100, 200), Ok(100..200));
    assert_eq!(checked_user_range(199, 1, 100, 200), Ok(199..200));
}

#[test]
fn rejects_ranges_crossing_either_boundary() {
    assert_eq!(
        checked_user_range(99, 1, 100, 200),
        Err(RangeError::OutOfBounds)
    );
    assert_eq!(
        checked_user_range(199, 2, 100, 200),
        Err(RangeError::OutOfBounds)
    );
    assert_eq!(
        checked_user_range(200, 1, 100, 200),
        Err(RangeError::OutOfBounds)
    );
}

#[test]
fn rejects_address_overflow() {
    assert_eq!(
        checked_user_range(usize::MAX, 1, 0, usize::MAX),
        Err(RangeError::AddressOverflow)
    );
    assert_eq!(
        checked_user_range(100, usize::MAX, 0, usize::MAX),
        Err(RangeError::AddressOverflow)
    );
}

#[test]
fn empty_range_may_use_the_exclusive_end() {
    assert_eq!(checked_user_range(100, 0, 100, 200), Ok(100..100));
    assert_eq!(checked_user_range(200, 0, 100, 200), Ok(200..200));
    assert_eq!(
        checked_user_range(usize::MAX, 0, 0, usize::MAX),
        Ok(usize::MAX..usize::MAX)
    );
    assert_eq!(
        checked_user_range(201, 0, 100, 200),
        Err(RangeError::OutOfBounds)
    );
}

#[test]
fn rejects_reversed_user_bounds() {
    assert_eq!(
        checked_user_range(100, 0, 200, 100),
        Err(RangeError::InvalidBounds)
    );
}

#[test]
fn empty_user_region_accepts_only_its_empty_range() {
    assert_eq!(checked_user_range(100, 0, 100, 100), Ok(100..100));
    assert_eq!(
        checked_user_range(100, 1, 100, 100),
        Err(RangeError::OutOfBounds)
    );
}
