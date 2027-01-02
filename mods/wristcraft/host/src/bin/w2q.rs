//! `w2q places SCENE LABEL X,Y,Z RULE...` and `w2q rates POSES LABEL RULE...`; a rule is `today`, `mod` or `MOVED:TURNED[:rest]`.
//! Rows of `watch_host::w2q`; env ONLY=<prefix> keeps the movements of that name.
use watch_host::w2q;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "places" => {
            let v: Vec<f64> = args[3].split(',').map(|x| x.parse().expect("spot")).collect();
            w2q::places(&args[1], &args[2], [v[0], v[1], v[2]], &args[4..]);
        }
        "rates" => w2q::rates(&args[1], &args[2], &args[3..]),
        _ => panic!("places | rates"),
    }
}
