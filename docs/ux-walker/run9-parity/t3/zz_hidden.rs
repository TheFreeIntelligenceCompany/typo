use semver::Version;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashSet};

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

#[test]
fn ord_agrees_with_eq_for_build_metadata() {
    let items = [
        "1.0.0+0", "1.0.0+00", "1.0.0+1", "1.0.0+01", "1.0.0+001", "1.0.0+2", "1.0.0+02",
        "1.0.0+002", "1.0.0+10", "1.0.0+010", "1.0.0+a", "1.0.0+a.01", "1.0.0+a.1", "1.0.0+a.1.b",
        "1.0.0-rc.1+007", "1.0.0-rc.1+7", "1.0.0",
    ];
    for a in items {
        for b in items {
            let (va, vb) = (v(a), v(b));
            assert_eq!(
                va.cmp(&vb) == Ordering::Equal,
                va == vb,
                "Ord/Eq disagree for {a} vs {b}"
            );
            assert_eq!(va.cmp(&vb), vb.cmp(&va).reverse(), "not antisymmetric {a} {b}");
            assert_eq!(va.partial_cmp(&vb), Some(va.cmp(&vb)));
        }
    }
}

#[test]
fn btreeset_keeps_distinct_versions() {
    let mut set = BTreeSet::new();
    for s in ["1.0.0+01", "1.0.0+1", "1.0.0+001", "1.0.0+0", "1.0.0+00"] {
        set.insert(v(s));
    }
    assert_eq!(set.len(), 5);
    assert!(set.contains(&v("1.0.0+001")) && set.contains(&v("1.0.0+01")));
    let mut again = BTreeSet::new();
    for s in ["1.0.0+00", "1.0.0+0", "1.0.0+001", "1.0.0+1", "1.0.0+01"] {
        again.insert(v(s));
    }
    assert_eq!(again.len(), 5);
    let hs: HashSet<Version> = set.iter().cloned().collect();
    assert_eq!(hs.len(), 5);
}

#[test]
fn documented_build_metadata_order() {
    // 0 < 00 < 1 < 01 < 001 < 2 < 02 < 002 < 10
    let expected = [
        "1.0.0+0", "1.0.0+00", "1.0.0+1", "1.0.0+01", "1.0.0+001", "1.0.0+2", "1.0.0+02",
        "1.0.0+002", "1.0.0+10",
    ];
    let mut shuffled: Vec<Version> = [8usize, 3, 0, 5, 1, 7, 2, 6, 4]
        .iter()
        .map(|&i| v(expected[i]))
        .collect();
    shuffled.sort();
    let got: Vec<String> = shuffled.iter().map(|x| x.to_string()).collect();
    assert_eq!(got, expected);
    let mut rev: Vec<Version> = expected.iter().rev().map(|s| v(s)).collect();
    rev.sort();
    let got2: Vec<String> = rev.iter().map(|x| x.to_string()).collect();
    assert_eq!(got2, expected);
}

#[test]
fn prerelease_ordering_unchanged() {
    assert!(v("1.0.0-alpha.9") < v("1.0.0-alpha.10"));
    assert!(v("1.0.0-alpha.1") < v("1.0.0-alpha.beta"));
    assert!(v("1.0.0-rc.1") < v("1.0.0"));
    assert!(v("1.0.0+1") < v("1.0.0+10"));
    assert!(v("1.0.0+a.1") < v("1.0.0+a.1.b"));
}
