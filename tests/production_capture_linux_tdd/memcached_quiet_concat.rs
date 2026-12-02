use super::*;

const APPENDQ: u8 = 0x19;
const PREPENDQ: u8 = 0x1a;

pub(super) fn traffic(s: &mut TcpStream) {
    let key = b"quiet-concat";
    let missing = b"quiet-concat-absent";
    let seed = b"\x81\x0a\0\xff";
    s.write_all(&request(1, key, seed, 1)).unwrap();
    let (initial_cas, _) = response_with_cas(s, 1, 0, 1);
    assert_ne!(initial_cas, [0; 8]);

    let mut pipeline = Vec::new();
    for i in 0..17u8 {
        pipeline.extend(request(APPENDQ, key, &[0xa0 + i], 2 + 2 * u32::from(i)));
        pipeline.extend(request(PREPENDQ, key, &[i], 3 + 2 * u32::from(i)));
    }
    for (i, op) in [APPENDQ, PREPENDQ].into_iter().enumerate() {
        pipeline.extend(request(op, missing, b"absent", 36 + i as u32));
    }
    // The successful concatenations have advanced this item's version.
    for (i, op) in [APPENDQ, PREPENDQ].into_iter().enumerate() {
        let mut stale = request(op, key, b"stale", 38 + i as u32);
        stale[16..24].copy_from_slice(&initial_cas);
        pipeline.extend(stale);
    }
    pipeline.extend(request(10, b"", b"", 40));
    pipeline.extend(request(0, key, b"", 41));
    pipeline.extend(request(0, missing, b"", 42));
    s.write_all(&pipeline).unwrap();

    for (op, status, id) in [
        (APPENDQ, 5, 36),
        (PREPENDQ, 5, 37),
        (APPENDQ, 2, 38),
        (PREPENDQ, 2, 39),
        (10, 0, 40),
    ] {
        response(s, op, status, id);
    }
    let mut expected: Vec<u8> = (0..17).rev().collect();
    expected.extend(seed);
    expected.extend(0xa0..=0xb0);
    assert_eq!(response(s, 0, 0, 41), expected);
    response(s, 0, 1, 42);
}
