use learning_core::pipe::{PipeBuffer, CAPACITY};
use std::collections::VecDeque;

#[test]
fn partial_writes_and_failed_reads_preserve_fifo_order() {
    let mut pipe = PipeBuffer::new();
    let mut expected = VecDeque::<u8>::new();
    for step in 0..4096 {
        let input: Vec<_> = (0..step * 263 % 1501).map(|i| (i + step) as u8).collect();
        let written = input.len().min(CAPACITY - expected.len());
        assert_eq!(pipe.write(&input), written);
        expected.extend(&input[..written]);
        assert_eq!(pipe.is_full(), expected.len() == CAPACITY);

        let limit = step * 577 % 1351;
        let n = expected.len().min(limit);
        let fail = step % 5 == 1 && n != 0;
        let result = pipe.read_with(limit, |bytes| {
            assert_eq!(bytes, &expected.make_contiguous()[..n]);
            if fail {
                Err(())
            } else {
                Ok(())
            }
        });
        if fail {
            assert_eq!(result, Err(()));
        } else {
            assert_eq!(result, Ok(n));
            expected.drain(..n);
        }
        assert_eq!(pipe.is_empty(), expected.is_empty());
    }
}
