use mapache_core::continuity::{continuity, Break};
use mapache_core::testkit::Builder;
use mapache_core::{Member, NodeIdx, Prim};
use mapache_tools::SortMembers;

#[test]
fn routes_mapped_right_stay_clean_when_sorted() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut rand = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for route in 0..1500 {
        let mut b = Builder::new();
        let mut at = 0.0;
        let mut node = |b: &mut Builder| {
            at += 0.001;
            b.point(0.0, at)
        };
        let mut members: Vec<(Prim, &str)> = Vec::new();
        let way = |b: &mut Builder, members: &mut Vec<(Prim, &str)>, nodes: &[NodeIdx], role: bool, rand: &mut dyn FnMut(u64) -> u64| {
            let drawn_back = rand(2) == 0;
            let mut ns = nodes.to_vec();
            if drawn_back {
                ns.reverse();
            }
            let r = match (role, drawn_back) {
                (false, _) => "",
                (true, false) => "forward",
                (true, true) => "backward",
            };
            members.push((Prim::Way(b.way(&ns, &[])), r));
        };
        let lane = |b: &mut Builder, node: &mut dyn FnMut(&mut Builder) -> NodeIdx, from: NodeIdx, to: NodeIdx, n: u64| {
            let mut stops = vec![from];
            stops.extend((1..n).map(|_| node(b)));
            stops.push(to);
            stops.windows(2).map(|w| [w[0], w[1]]).collect::<Vec<_>>()
        };
        let mut cur = node(&mut b);
        let first = node(&mut b);
        way(&mut b, &mut members, &[cur, first], false, &mut rand);
        cur = first;
        for _ in 0..1 + rand(5) {
            if rand(4) == 0 {
                members.push((Prim::Node(node(&mut b)), "stop"));
            }
            match rand(6) {
                0 => {
                    let next = node(&mut b);
                    way(&mut b, &mut members, &[cur, next], false, &mut rand);
                    cur = next;
                }
                1 => {
                    let m = node(&mut b);
                    let out = lane(&mut b, &mut node, cur, m, 1 + rand(3));
                    let back = lane(&mut b, &mut node, m, cur, 1 + rand(3));
                    let order = rand(3);
                    let back_listed: Vec<[NodeIdx; 2]> = if order == 1 { back.clone() } else { back.iter().rev().copied().collect() };
                    let (first, second) = if order == 2 { (back_listed, out) } else { (out, back_listed) };
                    for w in first.iter().chain(&second) {
                        way(&mut b, &mut members, w, true, &mut rand);
                    }
                    cur = m;
                }
                2 => {
                    let [r1, r2, r3, r4] = [node(&mut b), node(&mut b), node(&mut b), node(&mut b)];
                    way(&mut b, &mut members, &[cur, r1], true, &mut rand);
                    way(&mut b, &mut members, &[r2, cur], true, &mut rand);
                    members.push((Prim::Way(b.way(&[r1, r2, r3, r4, r1], &[("junction", "roundabout")])), ""));
                    let s = node(&mut b);
                    way(&mut b, &mut members, &[r3, s], true, &mut rand);
                    way(&mut b, &mut members, &[s, r4], true, &mut rand);
                    cur = s;
                }
                3 => {
                    let loop_ = lane(&mut b, &mut node, cur, cur, 3 + rand(2));
                    for w in &loop_ {
                        way(&mut b, &mut members, w, true, &mut rand);
                    }
                    let next = node(&mut b);
                    way(&mut b, &mut members, &[cur, next], false, &mut rand);
                    cur = next;
                }
                4 => {
                    let m = node(&mut b);
                    let end = node(&mut b);
                    for w in lane(&mut b, &mut node, cur, m, 1 + rand(2)) {
                        way(&mut b, &mut members, &w, true, &mut rand);
                    }
                    let dead = b.way(&[m, end], &[]);
                    members.push((Prim::Way(dead), ""));
                    members.push((Prim::Way(dead), ""));
                    for w in lane(&mut b, &mut node, m, cur, 1 + rand(2)) {
                        way(&mut b, &mut members, &w, true, &mut rand);
                    }
                }
                _ => {
                    for _ in 0..2 {
                        let m = node(&mut b);
                        for w in lane(&mut b, &mut node, cur, m, 1 + rand(2)).iter().chain(lane(&mut b, &mut node, m, cur, 1 + rand(2)).iter().rev()) {
                            way(&mut b, &mut members, w, true, &mut rand);
                        }
                        cur = m;
                    }
                }
            }
        }
        let next = node(&mut b);
        way(&mut b, &mut members, &[cur, next], false, &mut rand);
        let r = b.rel(&members, &[("type", "route")]);
        let ds = b.done();
        let listed = ds.relation(r).members.clone();
        let marks = |m: &[Member]| continuity(&ds, m).iter().enumerate().filter(|(_, k)| (k.marked() || k.branch) && !matches!(k.brk, Break::UTurn { .. })).map(|(i, k)| (i, k.brk.clone())).collect::<Vec<_>>();
        let roles = |m: &[Member]| m.iter().map(|x| match x.prim { Prim::Way(w) => format!("w{}{:?}:{}", w.0, ds.way(w).nodes.iter().map(|n| n.0).collect::<Vec<_>>(), ds.str(x.role)), p => format!("{p:?}") }).collect::<Vec<_>>();
        assert_eq!(marks(&listed), [], "route {route}, as mapped: {:?}", roles(&listed));
        for from in 0..listed.len() {
            let sorted = SortMembers::sorted(&ds, r, from);
            assert_eq!(marks(&sorted), [], "route {route}, sorted from {from}: {:?}\nfrom {:?}", roles(&sorted), roles(&listed));
        }
    }
}
