use super::*;
use crate::{
    ownership::{ByteRange, FlowInstruction, LabelOrigin, SlotId},
    symbol::SymbolKind,
};

fn symbol(p: &crate::Program, name: &str) -> crate::symbol::SymbolId {
    p.symbols()
        .symbols()
        .iter()
        .find(|s| s.name == name && s.kind == SymbolKind::Field)
        .unwrap()
        .id
}
fn named<'a>(
    p: &'a crate::Program,
    table: &'a AddressTable,
    body: &crate::ownership::BodyOwnership,
    name: &str,
) -> Vec<(MemoryLocation, SlotId, PositionCoverageTemplate)> {
    let mut result = vec![];
    let ids = p.ownership().unwrap().identities();
    for location in table
        .coverage()
        .locations()
        .filter(|loc| loc.body == body.effects.key)
    {
        for slot in table.coverage().slots() {
            let Some(template) = table.coverage().at(location, CoverageSide::After, slot) else {
                continue;
            };
            let label = ids.owner_label(template.position.owner).unwrap();
            if let Some(LabelOrigin::Binding(s)) = ids.label_origin(label)
                && p.symbols().symbol(s).unwrap().name == name
            {
                result.push((location.clone(), slot, template));
            }
        }
    }
    result
}
#[test]
fn struct_coverage_publishes_holes_and_restores_the_original_field_bindings() {
    let p = super::tests::planned(
        "struct Data{a:i64;b:i64;c:i64;new(){self.a=1;self.b=2;self.c=3;}}fn inspect(data:Data{a,c}){data.a=4;data.c=5;}fn run(){let original=Data::new();inspect(original);let result=original.b;}",
    );
    let a = symbol(&p, "a");
    let b = symbol(&p, "b");
    let c = symbol(&p, "c");
    let mut hole = false;
    let mut restored = false;
    let mut receiver = false;
    for plan in p.memory().unwrap().bodies() {
        let body = p.ownership().unwrap().body(&plan.key).unwrap();
        let table = p.addresses().unwrap().body(&plan.key).unwrap();
        for (_, _, cov) in named(&p, table, body, "original") {
            let paths = cov
                .regions
                .iter()
                .map(|r| r.path.clone())
                .collect::<Vec<_>>();
            if paths == vec![vec![Component::Field(b)]] {
                hole = true;
            }
            if hole
                && paths.iter().any(|p| p == &vec![Component::Field(a)])
                && paths.iter().any(|p| p == &vec![Component::Field(c)])
            {
                restored = true;
            }
        }
        for (_, _, cov) in named(&p, table, body, "data") {
            let coverage = cov.known(table).unwrap();
            if coverage.regions.len() == 2 {
                assert!(
                    coverage
                        .regions
                        .iter()
                        .all(|r| r.path == vec![Component::Field(a)]
                            || r.path == vec![Component::Field(c)])
                );
                let mut forbidden = coverage.regions[0].clone();
                forbidden.path = vec![Component::Field(b)];
                assert_eq!(coverage.permits(&forbidden), Err(AddressError::OutOfBounds));
                receiver = true;
            }
        }
    }
    assert!(hole && restored && receiver);
}
#[test]
fn nested_structs_tuples_and_zero_sized_components_keep_typed_paths() {
    let p = super::tests::planned(
        "struct Empty{new(){}}struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}struct Data{left:Pair;right:Pair;empty:Empty;new(){self.left=Pair::new();self.right=Pair::new();self.empty=Empty::new();}}fn update(data:Data{left.a,right.b,empty}){data.left.a=4;data.right.b=5;}fn run(){let data=Data::new();update(data);let pair=(1,2);}",
    );
    let left = symbol(&p, "left");
    let right = symbol(&p, "right");
    let a = symbol(&p, "a");
    let b = symbol(&p, "b");
    let empty = symbol(&p, "empty");
    let mut seen = false;
    let mut tuple = false;
    for plan in p.memory().unwrap().bodies() {
        let table = p.addresses().unwrap().body(&plan.key).unwrap();
        let body = p.ownership().unwrap().body(&plan.key).unwrap();
        for (_, _, cov) in named(&p, table, body, "data") {
            if cov.regions.len() == 3
                && cov
                    .regions
                    .iter()
                    .any(|r| r.path == vec![Component::Field(left), Component::Field(a)])
            {
                assert!(
                    cov.regions
                        .iter()
                        .any(|r| r.path == vec![Component::Field(right), Component::Field(b)])
                );
                let zero = cov
                    .regions
                    .iter()
                    .find(|r| r.path == vec![Component::Field(empty)])
                    .unwrap();
                assert_eq!(zero.start, zero.end.unwrap());
                seen = true;
            }
        }
        for (_, _, cov) in named(&p, table, body, "pair") {
            if cov.regions.len() == 2 {
                assert_eq!(cov.regions[0].path, vec![Component::Index(0)]);
                assert_eq!(cov.regions[1].path, vec![Component::Index(1)]);
                tuple = true;
            }
        }
    }
    assert!(seen && tuple);
}
#[test]
fn flat_region_checks_reject_cross_hole_and_sibling_access_even_at_the_same_address() {
    let p = super::tests::planned("fn run(){let value=1;}");
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let original = p
        .addresses()
        .unwrap()
        .body(&plan.key)
        .unwrap()
        .coverage()
        .iter()
        .find(|c| !c.regions.is_empty())
        .unwrap();
    let mut table = AddressTable::default();
    let address = table
        .declare(
            StoragePlace {
                base: StorageBase::Input(0),
                offset: 0,
            },
            AddressSize::Known(32),
            8,
        )
        .unwrap();
    let region = |start, end| BoundedRegion {
        path: vec![],
        address,
        bounds: ByteRange { start, end },
    };
    let coverage = PositionCoverage {
        position: original.position.clone(),
        ty: original.ty,
        regions: vec![region(0, 8), region(16, 24)],
        instances: BTreeMap::new(),
    };
    assert!(coverage.check(&table, &region(0, 8), 8).is_ok());
    assert_eq!(
        coverage.check(&table, &region(7, 17), 1),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(
        coverage.narrow(vec![region(8, 16)]),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(
        coverage.check(&table, &region(1, 8), 8),
        Err(AddressError::Misaligned)
    );
    let mut sibling = region(0, 0);
    sibling.path = vec![Component::Index(1)];
    assert_eq!(coverage.permits(&sibling), Err(AddressError::OutOfBounds));
    let mut cursor = CursorModel::new(1024);
    let instance = cursor.reserve_guarded(32, 8, 16).unwrap();
    let mut bindings = AddressBindings::default();
    bindings.bind(
        StorageBase::Input(0),
        cursor.bounded_address(instance).unwrap(),
    );
    let coverage = coverage.bind(&table, &bindings, &cursor).unwrap();
    assert_eq!(
        bindings.access_coverage(&table, &coverage, &region(7, 17), &mut cursor, 1),
        Err(AddressError::OutOfBounds)
    );
    assert_eq!(cursor.committed_bytes(), 0);
    bindings
        .access_coverage(&table, &coverage, &region(16, 24), &mut cursor, 8)
        .unwrap();
    cursor.release(instance).unwrap();
    assert_eq!(
        bindings.access_coverage(&table, &coverage, &region(16, 24), &mut cursor, 8),
        Err(AddressError::DeadAllocation)
    );
    let reused = cursor.reserve_guarded(32, 8, 16).unwrap();
    bindings.bind(
        StorageBase::Input(0),
        cursor.bounded_address(reused).unwrap(),
    );
    assert_eq!(
        bindings.access_coverage(&table, &coverage, &region(16, 24), &mut cursor, 8),
        Err(AddressError::ConflictingBinding)
    );
    assert_eq!(
        coverage.bind(&table, &bindings, &cursor),
        Err(AddressError::ConflictingBinding)
    );
    cursor.release(reused).unwrap();
}
#[test]
fn slice_coverage_resolves_runtime_extents_and_excludes_the_acquired_interval() {
    let p = super::tests::planned("fn slice(bytes:[u8]){{let part:=bytes[1..3];}}");
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let body = p.ownership().unwrap().body(&plan.key).unwrap();
    let table = p.addresses().unwrap().body(&plan.key).unwrap();
    let (i, source, output) = table
        .coverage()
        .locations()
        .find_map(|location| {
            if location.body != plan.key || !location.calls.is_empty() {
                return None;
            }
            match &body.effects.graph.blocks[location.block.0].instructions[location.instruction?]
                .instruction
            {
                FlowInstruction::ByteRange { source, output, .. } => {
                    Some((location, source.slot, *output))
                }
                _ => None,
            }
        })
        .unwrap();
    let whole = table
        .coverage()
        .at(i, CoverageSide::Before, source)
        .unwrap();
    let masked = table.coverage().at(i, CoverageSide::After, source).unwrap();
    let part = table.coverage().at(i, CoverageSide::After, output).unwrap();
    assert_eq!(
        masked
            .regions
            .iter()
            .map(|r| (r.start, r.end))
            .collect::<Vec<_>>(),
        vec![(0, Some(1)), (3, None)]
    );
    let mut cursor = CursorModel::new(1024);
    let descriptor = cursor.reserve(Layout { size: 16, align: 8 }).unwrap();
    let data = cursor.reserve_guarded(8, 1, 1).unwrap();
    let backing = cursor.bounded_address(data).unwrap();
    let mut bindings = AddressBindings::default();
    bindings.bind(
        StorageBase::Input(0),
        cursor.bounded_address(descriptor).unwrap(),
    );
    assert_eq!(
        whole.resolve(table, &bindings, &cursor),
        Err(AddressError::Unbound)
    );
    let AddressLocation::SequenceData {
        descriptor: source_descriptor,
    } = table.get(whole.regions[0].address).unwrap().location
    else {
        panic!()
    };
    let AddressLocation::SequenceData {
        descriptor: part_descriptor,
    } = table.get(part.regions[0].address).unwrap().location
    else {
        panic!()
    };
    bindings
        .bind_sequence_data(table, source_descriptor, backing, 6, &cursor)
        .unwrap();
    let selected = cursor.derive_address(backing, 1, 2, 1).unwrap();
    bindings
        .bind_sequence_data(table, part_descriptor, selected, 2, &cursor)
        .unwrap();
    let full = whole.resolve(table, &bindings, &cursor).unwrap();
    let partial = part.resolve(table, &bindings, &cursor).unwrap();
    let holes = masked.resolve(table, &bindings, &cursor).unwrap();
    assert_eq!(full.regions[0].bounds, ByteRange { start: 0, end: 6 });
    assert_eq!(partial.regions[0].bounds, ByteRange { start: 0, end: 2 });
    assert_eq!(cursor.committed_bytes(), 0);
    let mut forbidden = holes.regions[0].clone();
    forbidden.bounds = ByteRange { start: 1, end: 3 };
    assert_eq!(
        bindings.access_coverage(table, &holes, &forbidden, &mut cursor, 1),
        Err(AddressError::OutOfBounds)
    );
    let mut widened = partial.regions[0].clone();
    widened.bounds.end = 3;
    assert_eq!(
        partial.narrow(vec![widened]),
        Err(AddressError::OutOfBounds)
    );
    let resolved = bindings
        .resolve(table, partial.regions[0].address, &cursor)
        .unwrap();
    assert_eq!(resolved.instance(), backing.instance());
    assert_eq!(resolved.start(), backing.start() + 1);
    cursor.release(data).unwrap();
    cursor.release(descriptor).unwrap();
}

#[test]
fn enum_coverage_keeps_variant_guards_and_excludes_inactive_payload_and_padding() {
    let p = super::tests::planned(
        "enum Choice{First(i64),Second(i64,i64),Empty}fn inspect(value:Choice){match value{Choice::First(a)=>{},Choice::Second(b,c)=>{},Choice::Empty=>{}}}fn run(){let chosen=Choice::First(1);let empty=Choice::Empty;}",
    );
    let mut unknown = false;
    let mut selected = false;
    let mut empty = false;
    for plan in p.memory().unwrap().bodies() {
        let table = p.addresses().unwrap().body(&plan.key).unwrap();
        let body = p.ownership().unwrap().body(&plan.key).unwrap();
        for (i, slot, cov) in named(&p, table, body, "value") {
            let entries = table
                .coverage()
                .conditional_regions(&i, CoverageSide::After, slot)
                .filter(|(_, row)| row.position == cov.position)
                .filter_map(|(guard, row)| match row.region.path.first() {
                    Some(Component::Alternative(tag, _)) => Some((*tag, guard, &row.region)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let tags = entries
                .iter()
                .map(|(tag, _, _)| tag)
                .collect::<BTreeSet<_>>();
            if tags.len() > 1 {
                assert!(cov.regions.iter().all(|region| region.path.is_empty()));
                for (tag, guard, region) in &entries {
                    assert!(
                        entries
                            .iter()
                            .all(|(other, condition, _)| tag == other || guard != condition)
                    );
                    let selected = PositionCoverageTemplate {
                        position: cov.position.clone(),
                        ty: cov.ty,
                        regions: vec![(*region).clone()],
                    }
                    .known(table)
                    .unwrap();
                    assert_eq!(
                        selected.check(table, &selected.regions[0], 1),
                        Ok(BoundsProof::RuntimeCheck)
                    );
                }
                unknown = true;
            }
        }
        for (_, _, cov) in named(&p, table, body, "chosen") {
            let tags = cov
                .regions
                .iter()
                .filter_map(|r| match r.path.first() {
                    Some(Component::Alternative(tag, _)) => Some(*tag),
                    _ => None,
                })
                .collect::<BTreeSet<_>>();
            if !tags.is_empty() {
                assert_eq!(tags.len(), 1);
                selected = true;
            }
        }
        for (_, _, cov) in named(&p, table, body, "empty") {
            if cov.regions.is_empty() {
                continue;
            }
            assert_eq!(cov.regions.len(), 1);
            assert!(cov.regions[0].path.is_empty());
            assert_eq!((cov.regions[0].start, cov.regions[0].end), (0, Some(4)));
            empty = true;
        }
    }
    assert!(unknown && selected && empty, "{unknown} {selected} {empty}");
}

#[test]
fn empty_slice_coverage_retains_distinct_positions_and_masks_no_source_bytes() {
    let p = super::tests::planned(
        "fn empty(bytes:[u8]){let first:=bytes[2..2];let second:=bytes[2..2];}",
    );
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let body = p.ownership().unwrap().body(&plan.key).unwrap();
    let table = p.addresses().unwrap().body(&plan.key).unwrap();
    let first = named(&p, table, body, "first");
    let second = named(&p, table, body, "second");
    let first = &first
        .iter()
        .find(|(_, _, c)| !c.regions.is_empty())
        .unwrap()
        .2;
    let second = &second
        .iter()
        .find(|(_, _, c)| !c.regions.is_empty())
        .unwrap()
        .2;
    assert_ne!(first.position, second.position);
    assert_eq!((first.regions[0].start, first.regions[0].end), (0, Some(0)));
    assert_eq!(
        (second.regions[0].start, second.regions[0].end),
        (0, Some(0))
    );
    for (_, _, source) in named(&p, table, body, "bytes") {
        assert_eq!(source.regions.len(), 1);
        assert_eq!((source.regions[0].start, source.regions[0].end), (0, None));
    }
}

#[test]
fn sequence_region_holes_preserve_disjoint_backing_and_restore_without_widening() {
    let p = super::tests::planned(
        "fn inspect(data:[u8]){{let first:=data[0];let middle:=data[2..4];let last=data[4];}let whole:=data;}",
    );
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let body = p.ownership().unwrap().body(&plan.key).unwrap();
    let table = p.addresses().unwrap().body(&plan.key).unwrap();
    let mut holes = false;
    let mut restored = false;
    for (_, _, coverage) in named(&p, table, body, "data") {
        let spans: Vec<_> = coverage
            .regions
            .iter()
            .filter(|r| r.path.is_empty())
            .map(|r| (r.start, r.end))
            .collect();
        if spans == [(1, Some(2)), (4, None)] {
            holes = true;
        }
        if holes && spans == [(0, None)] {
            restored = true;
        }
    }
    assert!(holes && restored);
    // Projection recipes require checked element bounds; they reserve no fresh
    // payload buffer and do not claim a static numeric address.
    let ids = p.ownership().unwrap().identities();
    let projections: Vec<_> = plan
        .addresses
        .iter()
        .filter(|(id, place)| {
            matches!(place.base, StorageBase::Projection(..)) && ids.address(**id).is_some()
        })
        .collect();
    assert!(!projections.is_empty());
    for (id, _) in projections {
        assert!(table.value(*id).unwrap().requires_runtime_check);
        assert!(
            !plan
                .reservations
                .iter()
                .any(|r| r.witness == *id && r.kind == ReservationKind::Value)
        );
    }
}

#[test]
fn element_holes_use_the_saved_padded_cell_stride() {
    let p = super::tests::planned("fn inspect(data:[i64]){let first:=data[1];let other=data[3];}");
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let body = p.ownership().unwrap().body(&plan.key).unwrap();
    let table = p.addresses().unwrap().body(&plan.key).unwrap();
    assert!(
        named(&p, table, body, "data")
            .iter()
            .any(|(_, _, coverage)| {
                let spans: Vec<_> = coverage
                    .regions
                    .iter()
                    .filter(|r| r.path.is_empty())
                    .map(|r| (r.start, r.end))
                    .collect();
                spans == [(0, Some(16)), (32, None)]
            })
    );
}

#[test]
fn nested_interval_holes_are_relative_to_the_derived_binding() {
    let p = super::tests::planned(
        "fn inspect(data:[u8]){let outer:=data[2..8];let inner:=outer[1..3];let other=outer[0];}",
    );
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let body = p.ownership().unwrap().body(&plan.key).unwrap();
    let table = p.addresses().unwrap().body(&plan.key).unwrap();
    assert!(
        named(&p, table, body, "outer")
            .iter()
            .any(|(_, _, coverage)| {
                let spans: Vec<_> = coverage
                    .regions
                    .iter()
                    .filter(|r| r.path.is_empty())
                    .map(|r| (r.start, r.end))
                    .collect();
                spans == [(0, Some(1)), (3, Some(6))]
            })
    );
}

#[test]
fn nodes_and_component_paths_select_the_same_guarded_bytes_as_the_slot() {
    let program = super::tests::planned(
        "struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}fn read_a(pair:Pair){let value=pair.a;{let loan:=pair.b;}let again=pair.a;}",
    );
    let pair = program
        .symbols()
        .symbols()
        .iter()
        .find(|s| s.name == "pair")
        .unwrap();
    let a = Component::Field(symbol(&program, "a"));
    let b = Component::Field(symbol(&program, "b"));
    let mut masked = false;
    let mut restored = false;
    let mut projected = false;
    for body in program.memory().unwrap().bodies() {
        let table = program.addresses().unwrap().body(&body.key).unwrap();
        let coverage = table.coverage();
        for loc in coverage.locations() {
            let [place] = coverage.node_places(loc, pair.declaration) else {
                continue;
            };
            let Some(root) = coverage.at_node(loc, CoverageSide::After, pair.declaration) else {
                continue;
            };
            assert_eq!(
                Some(&root),
                coverage.at(loc, CoverageSide::After, place.slot).as_ref()
            );
            for field in [a, b] {
                let part = coverage
                    .component_at(loc, CoverageSide::After, place.slot, &[field])
                    .unwrap();
                assert_eq!(part.position, root.position);
                assert_eq!(
                    part.regions,
                    root.regions
                        .iter()
                        .filter(|r| r.path == [field])
                        .cloned()
                        .collect::<Vec<_>>()
                );
                for region in &part.regions {
                    assert!(table.get(region.address).is_some());
                }
            }
            if root.regions.len() == 1 && root.regions[0].path == [a] {
                masked = true;
                assert_eq!(
                    table.resolve_symbol(pair.id, loc, CoverageSide::After),
                    Err(AddressError::Unavailable)
                );
            }
            restored |= masked && root.regions.len() == 2;
            for node in program.node_ids() {
                if let [operand] = coverage.node_places(loc, node)
                    && operand.slot == place.slot
                    && operand.path == [crate::ownership::Projection::Static(a)]
                {
                    let part = coverage.at_node(loc, CoverageSide::After, node).unwrap();
                    assert!(part.regions.iter().all(|r| r.path == [a]));
                    projected |= !part.regions.is_empty();
                }
            }
            let mut absent = loc.clone();
            absent.visit = usize::MAX;
            assert!(coverage.node_places(&absent, pair.declaration).is_empty());
            assert!(
                coverage
                    .at_node(&absent, CoverageSide::After, pair.declaration)
                    .is_none()
            );
        }
    }
    assert!(masked && restored && projected);
}

#[test]
fn index_occurrences_use_only_the_selection_at_the_current_visit() {
    let p = super::tests::planned("fn inspect(data:[i64]){let first:=data[1];let other=data[3];}");
    let body = p.execution_flow().unwrap().bodies.values().next().unwrap();
    let coverage = p
        .addresses()
        .unwrap()
        .body(&body.effects.key)
        .unwrap()
        .coverage();
    let mut seen = 0;
    for loc in coverage.locations() {
        let Some(index) = loc.instruction else {
            continue;
        };
        let inst = &body.effects.graph.blocks[loc.block.0].instructions[index].instruction;
        if let FlowInstruction::SequenceIndex {
            selection, source, ..
        } = inst
        {
            let [place] = coverage.node_places(loc, *selection) else {
                panic!("missing index operand")
            };
            assert_eq!(place.slot, source.slot);
            assert_eq!(
                place.path.last(),
                Some(&crate::ownership::Projection::Saved(*selection))
            );
            assert!(
                coverage
                    .at_node(loc, CoverageSide::Before, *selection)
                    .is_none()
            );
            let selected = coverage
                .at_node(loc, CoverageSide::After, *selection)
                .unwrap();
            assert!(
                selected
                    .regions
                    .iter()
                    .all(|region| !region.path.is_empty())
            );
            seen += 1;
        }
    }
    assert_eq!(seen, 2);
}
