use super::tests::planned;
use super::*;
use crate::{
    Program,
    ownership::{ByteRange, FlowInstruction, Place},
    symbol::SymbolId,
};
use BindingSide::*;

fn symbol(p: &Program, name: &str) -> SymbolId {
    p.symbols()
        .symbols()
        .iter()
        .find(|s| s.name == name)
        .unwrap()
        .id
}
fn named(p: &Program, body: &BodyMemoryPlan, name: &str) -> Option<Place> {
    let node = p.symbols().symbol(symbol(p, name)).unwrap().declaration;
    let lookup = p.bindings(&body.key)?;
    let loc = lookup
        .locations()
        .find(|l| l.body == body.key && l.calls.is_empty())?;
    let [place] = lookup.node_places(loc, node) else {
        return None;
    };
    Some(place.clone())
}
fn bytes(start: u64, end: u64) -> ByteRange {
    ByteRange { start, end }
}

#[test]
fn masked_fields_are_unavailable_but_siblings_keep_their_bindings_until_restitution() {
    let p = planned(
        "struct Data{a:i64;b:i64;c:i64;new(){self.a=1;self.b=2;self.c=3;}}fn inspect(data:Data{a,c}){data.a=4;data.c=5;}fn run(){let original=Data::new();inspect(original);let result=original.b;}",
    );
    let field = |name| Component::Field(symbol(&p, name));
    let mut loan = false;
    let mut restored = false;
    let mut receiver = false;
    for plan in p.memory().unwrap().bodies() {
        let lookup = p.bindings(&plan.key).unwrap();
        if let Some(data) = named(&p, plan, "original") {
            let mut initial = None;
            for step in &plan.steps {
                let loc = &step.location;
                let get = |f| lookup.resolve(loc, After, &data.component(field(f)));
                if let Ok(b) = get("b") {
                    if get("a").is_err() && get("c").is_err() && initial.is_some() {
                        assert_eq!(
                            lookup.resolve(loc, After, &data),
                            Err(AddressError::Unavailable)
                        );
                        assert_eq!(Some(b.id), initial);
                        loan = true;
                    } else if get("a").is_ok() && get("c").is_ok() {
                        initial = Some(b.id);
                        restored |= loan;
                    }
                }
            }
        }
        if let Some(data) = named(&p, plan, "data") {
            for loc in lookup.locations().filter(|l| l.body == plan.key) {
                let get = |f| lookup.resolve(loc, Before, &data.component(field(f)));
                if get("a").is_ok() && get("c").is_ok() {
                    assert!(get("b").is_err());
                    receiver = true;
                }
            }
        }
    }
    assert!(
        loan && restored && receiver,
        "loan={loan} restored={restored} receiver={receiver}"
    );
}

#[test]
fn exact_paths_include_tuples_nested_fields_and_zero_sized_positions() {
    let p = planned(
        "struct Empty{new(){}}struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}struct Data{left:Pair;right:Pair;empty:Empty;new(){self.left=Pair::new();self.right=Pair::new();self.empty=Empty::new();}}fn update(input:Data{left.a,right.b,empty}){input.left.a=4;input.right.b=5;}fn run(){let data=Data::new();update(data);let pair=(1,2);}",
    );
    let f = |name| Component::Field(symbol(&p, name));
    let mut nested = false;
    let mut tuple = false;
    for plan in p.memory().unwrap().bodies() {
        let lookup = p.bindings(&plan.key).unwrap();
        if let Some(data) = named(&p, plan, "input") {
            for loc in lookup.locations().filter(|l| l.body == plan.key) {
                let get = |field, child| {
                    lookup.resolve(loc, Before, &data.component(f(field)).component(f(child)))
                };
                if get("left", "a").is_ok() && get("right", "b").is_ok() {
                    assert!(get("left", "b").is_err());
                    assert!(get("right", "a").is_err());
                    assert_eq!(
                        lookup
                            .resolve(loc, Before, &data.component(f("empty")))
                            .unwrap()
                            .size
                            .fixed(),
                        Some(0)
                    );
                    nested = true;
                }
            }
        }
        if let Some(pair) = named(&p, plan, "pair") {
            tuple = lookup.locations().any(|loc| {
                (0..2).all(|i| {
                    lookup
                        .resolve(loc, After, &pair.component(Component::Index(i)))
                        .is_ok()
                })
            });
        }
    }
    assert!(nested && tuple, "nested={nested} tuple={tuple}");
}

#[test]
fn exact_range_keeps_initialized_bounds_and_instance_identity() {
    let p = planned("fn slice(bytes:[u8]){{let part:=bytes[1..3];}}");
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let lookup = p.bindings(&plan.key).unwrap();
    let table = p.addresses().unwrap().body(&plan.key).unwrap();
    let body = &p.execution_flow().unwrap().bodies[&plan.key];
    let (loc, source, target) = lookup
        .locations()
        .find_map(|loc| {
            match &body.effects.graph.blocks[loc.block.0].instructions[loc.instruction?].instruction
            {
                FlowInstruction::ByteRange { source, output, .. } => {
                    Some((loc, source, Place::whole(*output)))
                }
                _ => None,
            }
        })
        .unwrap();
    let whole = lookup.range(loc, Before, source, bytes(0, 6)).unwrap();
    let first = lookup.range(loc, After, source, bytes(0, 1)).unwrap();
    let selected = lookup.range(loc, After, &target, bytes(0, 2)).unwrap();
    assert_eq!(
        lookup.range(loc, After, source, bytes(1, 3)),
        Err(AddressError::Unavailable)
    );
    assert_eq!(
        lookup.range(loc, After, source, bytes(0, 4)),
        Err(AddressError::Unavailable)
    );
    assert_eq!(
        lookup.range(loc, After, &target, bytes(0, 3)),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(selected.narrow(bytes(0, 3)), Err(AddressError::OutOfBounds));
    assert_eq!(first.narrow(bytes(0, 2)), Err(AddressError::OutOfBounds));
    let mut cursor = CursorModel::new(1024);
    let data = cursor.reserve_guarded(8, 1, 1).unwrap();
    let backing = cursor.bounded_address(data).unwrap();
    let mut bindings = AddressBindings::default();
    let descriptor = |r: &BoundedRegion| {
        let AddressLocation::SequenceData { descriptor } = table.get(r.address()).unwrap().location
        else {
            panic!()
        };
        descriptor
    };
    assert_eq!(
        whole.bind(table, &bindings, &cursor),
        Err(AddressError::Unbound)
    );
    bindings
        .bind_sequence_data(table, descriptor(&whole), backing, 6, &cursor)
        .unwrap();
    let slice = cursor.derive_address(backing, 1, 2, 1).unwrap();
    bindings
        .bind_sequence_data(table, descriptor(&selected), slice, 2, &cursor)
        .unwrap();
    let selected = selected.bind(table, &bindings, &cursor).unwrap();
    assert_eq!(
        whole.bind(table, &bindings, &cursor).unwrap().bounds(),
        bytes(0, 6)
    );
    let too_large = lookup.range(loc, Before, source, bytes(0, 7)).unwrap();
    assert_eq!(
        too_large.bind(table, &bindings, &cursor),
        Err(AddressError::OutOfBounds)
    );
    let actual = bindings
        .resolve(table, selected.address(), &cursor)
        .unwrap();
    assert_eq!(
        (actual.instance(), actual.start()),
        (backing.instance(), backing.start() + 1)
    );
    assert_eq!(cursor.committed_bytes(), 0);
    selected.access(table, &bindings, &mut cursor, 1).unwrap();
    cursor.release(data).unwrap();
    assert_eq!(
        selected.access(table, &bindings, &mut cursor, 1),
        Err(AddressError::DeadAllocation)
    );
    let reused = cursor.reserve_guarded(8, 1, 1).unwrap();
    let next = cursor
        .derive_address(cursor.bounded_address(reused).unwrap(), 1, 2, 1)
        .unwrap();
    bindings
        .bind_sequence_data(table, descriptor(&selected), next, 2, &cursor)
        .unwrap();
    assert_eq!(
        selected.access(table, &bindings, &mut cursor, 1),
        Err(AddressError::ConflictingBinding)
    );
}

#[test]
fn interval_and_element_queries_use_relative_coordinates_and_padded_stride() {
    for (src, name, allowed, denied) in [
        (
            "fn inspect(data:[u8]){{let first:=data[0];let middle:=data[2..4];let last=data[4];}let whole:=data;}",
            "data",
            bytes(1, 2),
            bytes(2, 4),
        ),
        (
            "fn inspect(data:[i64]){let first:=data[1];let other=data[3];}",
            "data",
            bytes(0, 16),
            bytes(16, 32),
        ),
        (
            "fn inspect(data:[u8]){let outer:=data[2..8];let inner:=outer[1..3];let other=outer[0];}",
            "outer",
            bytes(3, 6),
            bytes(1, 3),
        ),
    ] {
        let p = planned(src);
        let plan = p.memory().unwrap().bodies().next().unwrap();
        let data = named(&p, plan, name).unwrap();
        let lookup = p.bindings(&plan.key).unwrap();
        let mut masked = false;
        let mut restored = false;
        for step in &plan.steps {
            let request = |bounds| lookup.range(&step.location, After, &data, bounds);
            if request(allowed).is_ok() {
                if request(denied) == Err(AddressError::Unavailable) {
                    if src.contains("middle") {
                        assert_eq!(request(bytes(0, 1)), Err(AddressError::Unavailable));
                    }
                    masked = true;
                } else if masked && request(denied).is_ok() {
                    restored = true;
                }
            }
        }
        assert!(masked, "{src}");
        if src.contains("middle") {
            assert!(restored);
        }
        if src.contains("first") {
            let table = p.addresses().unwrap().body(&plan.key).unwrap();
            let mut seen = false;
            for (&id, place) in &plan.addresses {
                if matches!(place.base, StorageBase::Projection(..)) {
                    assert!(table.value(id).unwrap().requires_runtime_check);
                    assert!(
                        !plan
                            .reservations
                            .iter()
                            .any(|r| r.witness == id && r.kind == ReservationKind::Value)
                    );
                    seen = true;
                }
            }
            assert!(seen);
        }
    }
}

#[test]
fn empty_selections_mask_no_bytes_and_have_distinct_bindings() {
    let p = planned("fn empty(bytes:[u8]){let first:=bytes[2..2];let second:=bytes[2..2];}");
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let lookup = p.bindings(&plan.key).unwrap();
    let [source, a, b] = ["bytes", "first", "second"].map(|n| named(&p, plan, n).unwrap());
    assert!(lookup.locations().any(|loc| {
        let check = |place| lookup.range(loc, After, place, bytes(0, 0));
        if let (Ok(x), Ok(y)) = (check(&a), check(&b)) {
            assert_ne!(x.address(), y.address());
            assert!(lookup.range(loc, After, &source, bytes(0, 4)).is_ok());
            assert_eq!(
                lookup.range(loc, After, &a, bytes(0, 1)),
                Err(AddressError::OutOfBounds)
            );
            true
        } else {
            false
        }
    }));
}

#[test]
fn node_and_place_lookups_agree_across_masks_and_backward_seeks() {
    let p = planned(
        "struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}fn read_a(pair:Pair){let value=pair.a;{let loan:=pair.b;}let again=pair.a;}",
    );
    let plan = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| named(&p, b, "pair").is_some())
        .unwrap();
    let pair = named(&p, plan, "pair").unwrap();
    let lookup = p.bindings(&plan.key).unwrap();
    let a = pair.component(Component::Field(symbol(&p, "a")));
    let b = pair.component(Component::Field(symbol(&p, "b")));
    let mut masked = false;
    let mut restored = false;
    let mut projected = false;
    for step in &plan.steps {
        let loc = &step.location;
        let resolve = |field| lookup.resolve(loc, After, field);
        if resolve(&a).is_err() {
            continue;
        }
        if resolve(&b).is_err() {
            masked = true;
            assert_eq!(
                lookup.resolve_symbol(symbol(&p, "pair"), loc, After),
                Err(AddressError::Unavailable)
            );
        } else {
            restored |= masked;
        }
        for node in p.node_ids() {
            if lookup.node_places(loc, node) == [a.clone()] {
                assert_eq!(lookup.resolve_node(loc, After, node), resolve(&a));
                projected = true;
            }
        }
    }
    assert!(masked && restored && projected);
    assert!(
        plan.steps
            .iter()
            .rev()
            .any(|s| lookup.resolve(&s.location, After, &a).is_ok()
                && lookup.resolve(&s.location, After, &b).is_err())
    );
}

#[test]
fn index_occurrences_use_only_the_selection_at_the_current_visit() {
    let p = planned("fn inspect(data:[i64]){let first:=data[1];let other=data[3];}");
    let body = p.execution_flow().unwrap().bodies.values().next().unwrap();
    let lookup = p.bindings(&body.effects.key).unwrap();
    let mut seen = 0;
    for loc in lookup.locations() {
        let Some(index) = loc.instruction else {
            continue;
        };
        if let FlowInstruction::SequenceIndex { selection, .. } =
            &body.effects.graph.blocks[loc.block.0].instructions[index].instruction
        {
            let [place] = lookup.node_places(loc, *selection) else {
                panic!()
            };
            assert_eq!(
                place.path.last(),
                Some(&crate::ownership::Projection::Saved(*selection))
            );
            assert!(lookup.resolve_node(loc, Before, *selection).is_err());
            assert_eq!(
                lookup.resolve_node(loc, After, *selection),
                lookup.resolve(loc, After, place)
            );
            seen += 1;
        }
    }
    assert_eq!(seen, 2);
}

#[test]
fn enum_payload_requests_respect_the_active_tag_and_exclude_padding() {
    let p = planned(
        "enum Choice{First(i64),Second(i64,i64),Empty}fn inspect(value:Choice){match value{Choice::First(a)=>{},Choice::Second(b,c)=>{},Choice::Empty=>{}}}fn run(){let chosen=Choice::First(1);let empty=Choice::Empty;}",
    );
    let first = Component::Alternative(symbol(&p, "First"), 0);
    let second = Component::Alternative(symbol(&p, "Second"), 0);
    for name in ["chosen", "empty", "value"] {
        let plan = p
            .memory()
            .unwrap()
            .bodies()
            .find(|b| named(&p, b, name).is_some())
            .unwrap();
        let data = named(&p, plan, name).unwrap();
        let q = p.bindings(&plan.key).unwrap();
        let mut seen = false;
        for step in &plan.steps {
            let get = |place: &Place| q.resolve(&step.location, Before, place);
            if get(&data).is_err() {
                continue;
            }
            if name == "chosen" {
                assert_eq!(get(&data.component(first)).unwrap().size.fixed(), Some(8));
            } else {
                assert!(get(&data.component(first)).is_err());
            }
            assert!(get(&data.component(second)).is_err());
            seen = true;
            break;
        }
        assert!(seen, "{name}");
    }
}

#[test]
fn nested_holders_keep_each_predecessor_masked_until_its_own_restitution() {
    let p = planned("fn run(data:i64){ {let x:=data;{let y:=x;y=1;}x=2;}data=3;}");
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let lookup = p.bindings(&plan.key).unwrap();
    let vars = ["data", "x", "y"].map(|name| named(&p, plan, name).unwrap());
    let mut trace = vec![];
    let mut address = None;
    for step in &plan.steps {
        let live = vars
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                lookup
                    .resolve(&step.location, After, v)
                    .ok()
                    .map(|a| (i, a.id))
            })
            .collect::<Vec<_>>();
        if live.is_empty() {
            continue;
        }
        assert_eq!(live.len(), 1);
        let (i, id) = live[0];
        assert_eq!(*address.get_or_insert(id), id);
        if trace.last() != Some(&i) {
            trace.push(i);
        }
    }
    assert_eq!(trace, [0, 1, 2, 1, 0]);
}
