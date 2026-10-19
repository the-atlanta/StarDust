//! Byte run-length codec used on snapshot data. Format: pairs of
//! (count:1..255, value). Round-trip is verified by the caller.

pub fn encode(input: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(input.len() / 2 + 16);
    let mut i = 0usize;
    while i < input.len() {
        let v = input[i];
        let mut run = 1usize;
        while i + run < input.len() && input[i + run] == v && run < 255 {
            run += 1;
        }
        out.push(run as u8);
        out.push(v);
        i += run;
    }
    out
}

pub fn decode(enc: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(enc.len() * 2);
    let mut i = 0usize;
    while i + 1 < enc.len() {
        let count = enc[i] as usize;
        let v = enc[i + 1];
        for _ in 0..count {
            out.push(v);
        }
        i += 2;
    }
    out
}

pub fn round_trip_ok(input: &[u8]) -> bool {
    let dec = decode(&encode(input));
    dec == input
}
