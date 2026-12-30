use qwcore::proto::checksum::*;
fn main() {
    for length in [0, 3, 55, 56, 64, 100] {
        let bytes = vec![42; length];
        print!("{} {}", crc_block(&bytes), block_checksum(&bytes));
        for sequence in [-1, 0, 7, 1020, 65537] {
            print!(" {}", sequence_crc(&bytes, sequence));
        }
        println!(" {} {}", sha1_hex(&bytes), sha3_hex(&bytes));
    }
    println!(
        "{}<end>",
        String::from_utf8_lossy(&rcon_line(b"synthetic", b"  status  \"now\"\n", 123456))
    );
}
