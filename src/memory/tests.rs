use super::*;
use crate::{
    Program, ast,
    ownership::OwnershipAnalyzer,
    program::{Architecture, OperatingSystem, Target},
    types::Type,
};
pub(crate) fn typed(source: &str) -> Program {
    typed_with_target(
        source,
        Some(Target {
            os: OperatingSystem::Linux,
            arch: Architecture::X86_64,
        }),
    )
}
fn typed_with_target(source: &str, target: Option<Target>) -> Program {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut input = crate::cst::consumer::Source::new(source);
    let tree = crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
        .parse()
        .unwrap();
    let mut p = Program::new(ast::Builder::new().source_file(&tree).unwrap());
    if let Some(target) = target {
        p.set_target(target);
    }
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    p
}
fn layouts(p: &Program) -> LayoutTable {
    let mut b = layout::Builder::new(p, p.ownership().unwrap().shapes(), Abi::default()).unwrap();
    for (ty, _) in p.ownership().unwrap().shapes().iter() {
        b.build(ty).unwrap();
    }
    b.table
}

#[test]
fn finalization_callbacks_save_the_nearest_active_capacity_for_later_emission() {
    let p = planned(
        "#(datastack:region_size=4K)struct Data{items:[i64];new(){}}fn run(){#(stack_region:max_size=8K){let data=Data::new();}}",
    );
    let body = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| {
            p.symbols()
                .symbol(p.symbols().lookup(p.root_scope(), "run").unwrap())
                .unwrap()
                .declaration
                == b.effects.key.declaration
        })
        .unwrap();
    let plan = p.memory().unwrap().body(&body.effects.key).unwrap();
    let mut found = false;
    for row in &body.proof.steps {
        if !row.calls.is_empty() || row.source.body != body.effects.key {
            continue;
        }
        if body
            .proof
            .actions(row)
            .any(|action| action.kind == crate::ownership::ActionKind::FinalizeElements)
        {
            assert_eq!(
                plan.finalization_contexts[&(row.block, row.instruction)]
                    .block
                    .unwrap()
                    .bytes,
                8192
            );
            found = true;
        }
    }
    assert!(found);
}
#[test]
fn layouts_use_saved_field_types_alignment_padding_tags_and_links() {
    let p = typed(
        "struct Item{a:u8;b:u64;new(){self.a=1;self.b=2;}}enum Choice{Small(u8),Large(u64)}fn run(){let value=Item::new();}",
    );
    let layouts = layouts(&p);
    let ty = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Struct { .. }))
        .unwrap()
        .0;
    let item = layouts.get(ty).unwrap();
    assert_eq!(item.layout, Layout { size: 32, align: 8 });
    let fields: Vec<_> = item.fields.values().collect();
    assert_eq!(fields[0].link_offset, 0);
    assert_eq!(fields[0].inline_offset, Some(8));
    assert_eq!(fields[1].link_offset, 16);
    assert_eq!(fields[1].inline_offset, Some(24));
    let e = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Enum { .. }))
        .unwrap()
        .0;
    let e = layouts.get(e).unwrap();
    assert_eq!(e.layout, Layout { size: 24, align: 8 });
    assert!(
        e.fields
            .values()
            .all(|f| f.link_offset == 8 && f.inline_offset == Some(16))
    );
}
#[test]
fn recursive_inline_layouts_are_rejected_in_any_build_order() {
    let p = typed("struct A{next:B;}struct B{next:A;}fn inspect(value:A){}");
    let ts: Vec<_> = p
        .ownership()
        .unwrap()
        .shapes()
        .iter()
        .filter_map(|(ty, _)| matches!(p.types().get(ty), Some(Type::Struct { .. })).then_some(ty))
        .collect();
    for &ty in &ts {
        let mut builder =
            layout::Builder::new(&p, p.ownership().unwrap().shapes(), Abi::default()).unwrap();
        assert!(matches!(
            builder.build(ty),
            Err(MemoryErrorKind::RecursiveLayout(_))
        ));
        assert!(ts.iter().all(|t| builder.table.get(*t).is_none()));
        // A failed DFS must not poison subsequent builds or turn another error
        // into a false cycle, nor cache a fabricated pointer layout.
        assert!(matches!(
            builder.build(ty),
            Err(MemoryErrorKind::RecursiveLayout(_))
        ));
    }
}

#[test]
fn unbounded_stored_cycles_fail_without_publishing_a_memory_resource() {
    for source in [
        "struct Node{next:Node;}fn run(){}",
        "enum List{End,Next(List)}fn run(){}",
        "struct Node{next:(u8,Node);}fn run(){}",
        "#(type:T)struct Wrapper{value:T;}struct Node{next:Wrapper<Node>;}fn run(){}",
        "struct A{next:B;}enum B{End,Next(A)}fn run(){}",
        "struct A{value:u8;next:A;}fn run(){let size=A::SIZE;}",
        "struct Node{next:Node;new(value:retain Node) #(return: value) {self.next=value;}}fn run(value:retain Node){let node=Node::new(value);}",
    ] {
        let mut p = typed(source);
        let ast = p.ast().clone();
        let ownership = p.ownership_resource().unwrap();
        let errors = MemoryPlanner::new().plan(&mut p).unwrap_err();
        assert!(
            matches!(errors[0].kind, MemoryErrorKind::RecursiveLayout(_)),
            "{source}: {errors:?}"
        );
        assert!(
            errors[0]
                .to_string()
                .contains("indirection must be explicit")
        );
        assert!(!p.has_memory_plan());
        assert!(p.layout_constants().is_none());
        assert!(p.addresses().is_none());
        assert_eq!(p.ast(), &ast);
        assert!(std::ptr::eq(p.ownership().unwrap(), ownership.as_ref()));
        if matches!(source.chars().next(), Some('s' | 'e')) && !source.contains("(u8,Node)") {
            assert!(
                p.node(errors[0].node)
                    .unwrap()
                    .as_any()
                    .is::<ast::StructDefinition>()
                    || p.node(errors[0].node)
                        .unwrap()
                        .as_any()
                        .is::<ast::EnumDefinition>()
            );
        }
    }
}

#[test]
fn explicitly_sized_recursive_storage_keeps_its_declared_representation() {
    let mut p = typed(
        "#(datastack:region_size=1K)struct Node{children:[Node];new(){}}fn run(){let node=Node::new();let size=Node::SIZE;}",
    );
    MemoryPlanner::new().plan(&mut p).unwrap();
    let memory = p.memory().unwrap();
    let node = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Struct { .. }))
        .unwrap()
        .0;
    assert_eq!(memory.layouts.size_of(node), Some(24));
    assert!(
        memory
            .layouts
            .get(node)
            .unwrap()
            .fields
            .values()
            .all(|f| f.inline_offset.is_some())
    );
    assert!(memory.bodies().any(|b| !b.regions.is_empty()));
    // Generic arguments are not stored fields. No spelling receives a special
    // pointer representation: the explicitly declared scalar handle is sized.
    let mut p = typed(
        "#(type:T)struct Handle{index:usize;}struct Node{next:Handle<Node>;}fn run(value:Node){}",
    );
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(
        p.memory()
            .unwrap()
            .layouts
            .iter()
            .filter(|(_, l)| l.kind == LayoutKind::Aggregate)
            .flat_map(|(_, l)| l.fields.values())
            .all(|f| f.inline_offset.is_some())
    );
}

#[test]
fn recursive_future_state_cannot_invent_a_link_only_frame_field() {
    let mut p = typed(
        "async fn recur(n:i64){yield;if n>0{n-=1;recur(n).await;}}fn run(){let n=1;let task=recur(n);}",
    );
    let errors = MemoryPlanner::new().plan(&mut p).unwrap_err();
    assert!(
        matches!(errors[0].kind, MemoryErrorKind::RecursiveLayout(_)),
        "{errors:?}"
    );
    assert!(
        p.node(errors[0].node)
            .unwrap()
            .as_any()
            .is::<ast::FunctionDefinition>()
    );
    assert!(!p.has_memory_plan());
}

#[test]
fn cursor_model_never_reuses_live_storage_or_ordinary_interior_holes() {
    let mut m = CursorModel::new(1024);
    let root = m.enter();
    let a = m.reserve(Layout { size: 8, align: 8 }).unwrap();
    let b = m
        .reserve(Layout {
            size: 16,
            align: 16,
        })
        .unwrap();
    assert_eq!(m.address(b).unwrap(), 16);
    m.release(a).unwrap();
    let c = m.reserve(Layout { size: 8, align: 8 }).unwrap();
    assert_eq!(m.address(c).unwrap(), 32);
    assert_eq!(m.reset(root), Err(ModelError::LiveReset));
    m.release(c).unwrap();
    m.release(b).unwrap();
    m.reset(root).unwrap();
    assert_eq!(m.cursor, 0);
}
#[test]
fn cursor_instances_alignment_capacity_and_projection_are_checked() {
    let mut m = CursorModel::new(64);
    let parent = m.enter();
    let storage = m.reserve(Layout { size: 32, align: 8 }).unwrap();
    let child = m.enter();
    let v = m.reserve(Layout { size: 8, align: 8 }).unwrap();
    assert_ne!(storage, v);
    assert_eq!(m.project(storage, 16, Layout { size: 8, align: 8 }), Ok(16));
    assert_eq!(
        m.project(storage, 31, Layout { size: 8, align: 8 }),
        Err(ModelError::InvalidProjection)
    );
    assert_eq!(m.reset(parent), Err(ModelError::ScopeOrder));
    m.release(v).unwrap();
    m.reset(child).unwrap();
    assert_eq!(m.address(storage), Ok(0));
    assert_eq!(
        m.reserve(Layout { size: 64, align: 8 }),
        Err(ModelError::Capacity)
    );
    m.release(storage).unwrap();
    m.reset(parent).unwrap();
}

pub(crate) fn planned(source: &str) -> Program {
    let mut p = typed(source);
    MemoryPlanner::new().plan(&mut p).unwrap();
    p
}
#[test]
fn baseline_reserves_on_demand_and_resets_only_finalized_scope_ranges() {
    let mut p = typed("fn run(){let first=1;{let second=2;second=3;}first=4;}");
    MemoryPlanner::baseline().plan(&mut p).unwrap();
    let m = p.memory().unwrap();
    let body = m.bodies().next().unwrap();
    assert!(!body.reservations.is_empty());
    assert!(body.placements.is_empty());
    assert!(body.steps.iter().any(|s| {
        s.events
            .iter()
            .any(|e| matches!(e, MemoryEvent::Reset { .. }))
    }));
    assert!(
        body.reservations
            .iter()
            .all(|r| r.point == ReservationPoint::AtConstruction)
    );
    for step in &body.steps {
        for event in &step.events {
            if let MemoryEvent::Reset { dead, .. } = event {
                for id in dead {
                    let root = body.reservations[id.0].witness;
                    assert!(!body.storage.is_live(step.after, root));
                }
            }
        }
    }
}
#[test]
fn transfers_and_returned_temporary_values_keep_input_storage() {
    let p = planned(
        "fn identity(value:i64)i64 #(return: value) {return value;}fn run(value:i64){let result=identity(value);}",
    );
    let m = p.memory().unwrap();
    let id = p.symbols().lookup(p.root_scope(), "identity").unwrap();
    let declaration = p.symbols().symbol(id).unwrap().declaration;
    let body = m
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    assert!(body.reservations.is_empty());
    assert!(
        body.returned
            .values()
            .all(|p| matches!(p.base, StorageBase::Input(0)))
    );
}
#[test]
fn owned_returns_use_pre_reserved_caller_destinations_and_preserve_actions() {
    let mut p = typed("fn make()i64{return 1;}fn run(){let value=make();}");
    assert!(MemoryPlanner::baseline().plan(&mut p).is_err());
    assert!(!p.has_memory_plan());
    MemoryPlanner::new().plan(&mut p).unwrap();
    let m = p.memory().unwrap();
    assert!(m.bodies().any(|b| {
        b.placements
            .iter()
            .any(|p| p.reason == PlacementReason::ResultDestination)
    }));
    let caller = m.bodies().find(|b| !b.calls.is_empty()).unwrap();
    let call = &caller.calls[0];
    let (block, index) = call.point;
    let scheduled = &caller.blocks[block.0].instructions[index];
    let destination = call.destination.as_ref().unwrap();
    let StorageBase::Reservation(slot) = destination.base else {
        panic!("caller must supply the return slot");
    };
    assert!(scheduled.reserve.contains(&caller.roots[slot.0]));
    assert!(!scheduled.release.contains(&caller.roots[slot.0]));
}
#[test]
fn constructor_components_are_placed_directly_in_one_result_reservation() {
    let p = planned("struct Item{number:i64;new(){self.number=1;}}fn run(){let item=Item::new();}");
    let m = p.memory().unwrap();
    assert!(m.bodies().any(|b| {
        b.placements
            .iter()
            .any(|p| matches!(p.reason, PlacementReason::InlineComponent { .. }))
    }));
}

#[test]
fn nested_reset_cannot_reclaim_a_surviving_parent_and_releases_keep_marks_valid() {
    let mut m = CursorModel::new(1024);
    let root = m.enter();
    let a = m.reserve(Layout { size: 16, align: 8 }).unwrap();
    let nested = m.enter();
    m.release(a).unwrap();
    assert_eq!(m.cursor, 16);
    let b = m.reserve(Layout { size: 8, align: 8 }).unwrap();
    assert_eq!(m.address(b), Ok(16));
    m.release(b).unwrap();
    m.reset(nested).unwrap();
    m.reset(root).unwrap();
    assert_eq!(m.cursor, 0);
}
#[test]
fn repeated_runtime_visits_have_distinct_live_instances_and_restore_padding() {
    let mut m = CursorModel::new(1024);
    let root = m.enter();
    let first = m.reserve(Layout { size: 1, align: 1 }).unwrap();
    let nested = m.enter();
    let a = m.reserve(Layout { size: 8, align: 8 }).unwrap();
    let b = m.reserve(Layout { size: 8, align: 8 }).unwrap();
    assert_ne!(a, b);
    assert_ne!(m.address(a).unwrap(), m.address(b).unwrap());
    m.release(a).unwrap();
    assert_eq!(m.address(b), Ok(16));
    m.release(b).unwrap();
    m.reset(nested).unwrap();
    assert_eq!(m.cursor, 1);
    m.release(first).unwrap();
    m.reset(root).unwrap();
}
#[test]
fn branch_results_share_a_destination_only_without_overlap() {
    let p = planned(
        "fn choose(flag:bool)i64{if flag{return 1;}return 2;}fn run(flag:bool){let value=choose(flag);}",
    );
    let body = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "choose")
        })
        .unwrap();
    assert_eq!(body.returned.values().collect::<BTreeSet<_>>().len(), 1);
    let mut p =
        typed("fn choose(flag:bool)i64{let left=1;let right=2;if flag{return left;}return right;}");
    MemoryPlanner::new().plan(&mut p).unwrap();
    let body = p.memory().unwrap().bodies().next().unwrap();
    assert_eq!(body.returned.values().collect::<BTreeSet<_>>().len(), 2);
    assert!(
        body.returned
            .values()
            .any(|p| matches!(p.base, StorageBase::Attached(_)))
    );
}
#[test]
fn input_field_projections_remain_dynamic_links_and_are_not_assumed_inline() {
    let p = planned(
        "struct Item{number:i64;}fn get(value:Item)i64 #(return:value.number){return value.number;}",
    );
    let body = p.memory().unwrap().bodies().next().unwrap();
    assert!(
        body.returned
            .values()
            .all(|p| matches!(p.base, StorageBase::Projection(_, _)))
    );
    assert!(body.reservations.is_empty());
}
#[test]
fn loops_keep_dynamic_instances_and_temporary_restoration_needs_no_storage_copy() {
    let p = planned("fn run(flag:bool){while flag{let a=1;}}");
    let body = p.memory().unwrap().bodies().next().unwrap();
    assert!(body.sites.iter().any(|s| s.repeated));
    assert!(body.steps.iter().any(|s| {
        s.events
            .iter()
            .any(|e| matches!(e, MemoryEvent::Reset { .. }))
    }));
}
#[test]
fn memory_publication_is_transactional_reusable_and_invalidated_by_upstream_changes() {
    let mut p = planned(
        "struct Item:read{number:i64;new(){self.number=1;}}fn run(){let value=Item::new();}",
    );
    let before = p.ast().clone();
    let saved = p.clone();
    let info = p.memory().unwrap() as *const _;
    assert!(
        MemoryPlanner {
            abi: Abi {
                pointer_size: 3,
                pointer_align: 2
            },
            optimize: true
        }
        .plan(&mut p)
        .is_err()
    );
    assert_eq!(p.memory().unwrap() as *const _, info);
    assert_eq!(p.ast(), &before);
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(p.has_memory_plan());
    assert!(saved.has_memory_plan());
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_memory_plan());
    assert!(saved.has_memory_plan());
}

#[test]
fn closure_capture_descriptors_are_planned() {
    let p = planned("fn run(value:i64){let action=|n:i64|{let copy=value;};action(1);}");
    let plan = p.memory().unwrap();
    assert!(plan.bodies().flat_map(|b|&b.sites).any(|s|matches!(p.types().get(s.key.ty),Some(Type::Callable(c)) if p.node(c.declaration).unwrap().as_any().is::<ast::ClosureExpression>())));
}

#[test]
fn pure_temporary_ownership_changes_do_not_create_datastack_reservations() {
    let p = planned("fn run(v:i64){let t:=v;}");
    assert!(
        p.memory()
            .unwrap()
            .bodies()
            .all(|b| b.reservations.is_empty())
    );
}
#[test]
fn unstarted_futures_have_layouts_without_running_their_bodies() {
    let p = planned("async fn work(v:i64){yield;}fn run(v:i64){let task=work(v);}");
    assert!(
        p.memory()
            .unwrap()
            .layouts
            .iter()
            .any(|(_, l)| l.kind == LayoutKind::Future)
    );
}

#[test]
fn opened_future_storage_is_pinned_by_the_existing_trace_until_invocation_completes() {
    let p = typed("async fn work(v:i64){yield;}async fn run(v:i64){work(v).await;}");
    let body = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.effects.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "run")
        })
        .unwrap();
    let step=body.proof.steps.iter().find(|s|matches!(s.operation.as_ref(),Some(crate::ownership::ProofOperation::Instruction(i)) if matches!(i.instruction,crate::ownership::FlowInstruction::OpenCapture{..}))).unwrap();
    let pinned = body
        .proof
        .storage
        .pins(step.endings[0].1)
        .collect::<BTreeSet<_>>();
    assert_eq!(pinned.len(), 1);
    let address = *pinned.first().unwrap();
    assert!(matches!(
        p.types().get(
            p.ownership()
                .unwrap()
                .identities()
                .address(address)
                .unwrap()
                .ty
        ),
        Some(Type::Future(_))
    ));
    let returned = body
        .proof
        .steps
        .iter()
        .find(|s| {
            s.calls.is_empty()
                && matches!(
                    s.operation.as_ref(),
                    Some(crate::ownership::ProofOperation::Call { .. })
                )
        })
        .unwrap();
    assert!(
        body.proof
            .storage
            .pins(returned.endings[0].1)
            .next()
            .is_none()
    );
}
#[test]
fn cancellation_reuses_saved_actions_and_preserves_persistent_frames() {
    let p = planned("async fn work(v:i64){yield;}fn run(v:i64){let task=work(v);}");
    let body = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| !b.cancellations.is_empty())
        .unwrap();
    assert!(body.cancellations.iter().any(|c| {
        c.events
            .iter()
            .any(|e| matches!(e, MemoryEvent::Reset { .. }))
    }));
    let p = planned("async fn work(){let value=1;yield;}");
    assert!(
        p.memory()
            .unwrap()
            .bodies()
            .any(|b| b.sites.iter().any(|s| s
                .placements
                .iter()
                .any(|p| matches!(p, SitePlacement::StateFrame { .. }))))
    );
}
#[test]
fn uninitialized_binding_placeholders_do_not_allocate_value_storage() {
    let p = planned("fn run(){let value=1;}");
    let body = p.memory().unwrap().bodies().next().unwrap();
    assert!(
        body.reservations
            .iter()
            .all(|r| r.site.0 < body.sites.len())
    );
    let before = p
        .ownership()
        .unwrap()
        .bodies()
        .next()
        .unwrap()
        .proof
        .steps
        .iter()
        .filter(|s| {
            s.actions
                .iter()
                .any(|&index| matches!(&p.ownership().unwrap().bodies().next().unwrap().proof.events[index].witness, crate::ownership::GuardedWitness::Action(a) if a.kind == crate::ownership::ActionKind::Reserve))
        })
        .count();
    assert!(before > 0);
    assert!(
        body.addresses
            .values()
            .any(|p| p.base == StorageBase::Vacant)
    );
}

#[test]
fn async_suspensions_keep_locals_and_pending_call_results_in_persistent_frame_slots() {
    let p = planned("async fn work(v:i64){yield;}async fn run(v:i64){work(v).await;}");
    let plan = p.memory().unwrap();
    assert!(plan.bodies().any(|b| b.frame.is_some()
        && b.sites.iter().any(|s| {
            s.placements
                .iter()
                .any(|p| matches!(p, SitePlacement::StateFrame { .. }))
        })));
    for body in plan.bodies() {
        for live in &body.suspension_live {
            assert!(
                live.iter()
                    .all(|p| !matches!(p.base, StorageBase::Reservation(_)))
            );
        }
    }
}

#[test]
fn emitted_baseline_events_execute_with_finalization_before_storage_release() {
    let mut p = typed("fn run(){let first=1;{let second=2;}first=3;}");
    MemoryPlanner::baseline().plan(&mut p).unwrap();
    let plan = p.memory().unwrap().bodies().next().unwrap();
    let mut model = CursorModel::new(4096);
    let mut marks = BTreeMap::new();
    let mut instances = BTreeMap::new();
    for event in plan
        .entry
        .iter()
        .chain(plan.steps.iter().flat_map(|s| &s.events))
    {
        match *event {
            MemoryEvent::Enter(scope) => {
                marks.insert(scope, model.enter());
            }
            MemoryEvent::Reserve(id) => {
                assert!(!instances.contains_key(&id));
                instances.insert(
                    id,
                    model
                        .reserve_record(&plan.reservations[id.0], None)
                        .unwrap(),
                );
            }
            MemoryEvent::Release(id) => {
                model.release(instances[&id]).unwrap();
            }
            MemoryEvent::Reset { scope, .. } => {
                model.reset(marks[&scope]).unwrap();
            }
            _ => {}
        }
    }
    assert_eq!(model.cursor, 0);
    let mut releases = 0;
    for step in &plan.steps {
        for event in &step.events {
            if let MemoryEvent::Release(id) = event {
                releases += 1;
                let root = plan.reservations[id.0].witness;
                assert!(!plan.storage.is_live(step.after, root));
            }
        }
    }
    assert!(releases > 0);
}

#[test]
fn initialized_destinations_are_not_overwritten_during_early_construction() {
    let mut p = typed(
        "struct Item{number:i64;new(){self.number=1;self.number=2;}}fn run(){let item=Item::new();}",
    );
    MemoryPlanner::new().plan(&mut p).unwrap();
    // Scalar replacement is an in-place Mutate primitive, not a second value
    // constructed over the live field. Its operand must keep separate storage.
    let info = p.memory().unwrap();
    let constructor = info
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
        })
        .unwrap();
    let mutation = p.ownership().unwrap()
        .body(&constructor.key)
        .unwrap()
        .proof
        .all_regional_actions()
        .find(|(_, a)| a.kind == crate::ownership::ActionKind::Mutate)
        .unwrap()
        .1
        .clone();
    assert!(matches!(
        constructor.addresses[&mutation.region].base,
        StorageBase::Result
    ));
    assert!(
        constructor
            .sites
            .iter()
            .filter(|s| s.key.kind == AllocationKind::Create)
            .all(|s| s
                .placements
                .iter()
                .all(|p| matches!(p, SitePlacement::Datastack { .. })))
    );
}

#[test]
fn nested_owned_construction_keeps_one_containing_reservation_and_original_effects() {
    let p = planned(
        "struct Number{value:i64;new(){self.value=1;}}struct Holder{number:Number;new(value:retain Number) #(return: value) {self.number=value;}}fn run(){let first=Number::new();let holder=Holder::new(first);}",
    );
    let info = p.memory().unwrap();
    let run = info
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "run")
        })
        .unwrap();
    assert!(
        run.reservations
            .iter()
            .any(|r| matches!(r.point, ReservationPoint::BeforeSite(_)))
    );
    let call = run
        .calls
        .iter()
        .find(|call| !call.inputs.is_empty())
        .unwrap();
    let (block, index) = call.point;
    let instruction = &run.blocks[block.0].instructions[index];
    assert!(!instruction.steps.is_empty());
    for &step in &instruction.steps {
        let location = &run.steps[step].location;
        assert_eq!(location.body, run.key);
        assert_eq!((location.block, location.instruction), (block, Some(index)));
    }
    let input = call.inputs[0].iter().next().unwrap();
    assert_eq!(
        run.place(*input).unwrap().base,
        call.destination.as_ref().unwrap().base
    );
}

#[test]
fn malformed_layouts_overflow_and_missing_prerequisites_fail_without_publication() {
    assert_eq!(Layout::new(1, 0), Err(MemoryErrorKind::InvalidLayout));
    assert_eq!(
        Layout::align_up(u64::MAX, 8),
        Err(MemoryErrorKind::Overflow)
    );
    let mut cursor = CursorModel::new(16);
    assert_eq!(
        cursor.reserve(Layout { size: 8, align: 0 }),
        Err(ModelError::InvalidLayout)
    );
    let id = cursor.reserve(Layout { size: 8, align: 8 }).unwrap();
    assert_eq!(
        cursor.project(id, 8, Layout { size: 0, align: 1 }),
        Err(ModelError::InvalidProjection)
    );
    assert_eq!(
        cursor.project(id, 0, Layout { size: 0, align: 0 }),
        Err(ModelError::InvalidLayout)
    );
    let mut p = typed("fn run(){}");
    p.set_target(p.target().unwrap());
    assert_eq!(
        MemoryPlanner::new().plan(&mut p).unwrap_err()[0].kind,
        MemoryErrorKind::OwnershipRequired
    );
    let mut p = typed_with_target("fn run(){}", None);
    assert_eq!(
        MemoryPlanner::new().plan(&mut p).unwrap_err()[0].kind,
        MemoryErrorKind::TargetRequired
    );
}

#[test]
fn async_called_frames_and_generic_instances_use_saved_concrete_layouts() {
    planned("async fn work(){let value=1;yield;}fn run(){let task=work();}");
    planned(
        "#(type:T)async fn identity(value:T)T #(return: value) {yield;return value;}async fn run(value:str){let result=identity(value).await;}",
    );
}

#[test]
fn active_resource_policies_are_never_silently_ignored() {
    let mut p = typed("#(datastack:region_stack_size=1K)fn run(){}");
    let errors = MemoryPlanner::new().plan(&mut p).unwrap_err();
    assert!(matches!(
        errors[0].kind,
        MemoryErrorKind::UnsupportedResource(_)
    ));
    assert!(
        p.node(errors[0].node)
            .unwrap()
            .as_any()
            .is::<ast::DataStackRegionSpec>()
    );
    assert_eq!(errors[0].span, p.node(errors[0].node).unwrap().span());
}

#[test]
fn nested_payload_rechecks_placement_when_its_parent_moves_into_result_storage() {
    // Data exists before ready can fail or select None. The outer result
    // can host Some, but the earlier Data construction needs its own slot.
    let p = planned(
        r#"
        #(datastack:region_size=4K)
        #(type:T)
        enum Maybe { Some(T), None }
        #(type:T)
        enum Outcome { Ok(T), #(?) Err(i64) }
        struct Data {
            value: i64;
            new() { self.value=42; }
            fn ready(self) Outcome<bool> { return Outcome::Ok(true); }
        }
        fn test() Outcome<Maybe<Data>> {
            let msg = Data::new();
            let ok = msg.ready()?;
            if !ok { return Outcome::Ok(Maybe::None); }
            return Outcome::Ok(Maybe::Some(msg));
        }
        fn main() i64 {
            match test() {
                Outcome::Ok(Maybe::Some(x)) => { let n = x.value; return n; },
                _ => { return 1; }
            }
        }
        "#,
    );
    let body = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "test")
        })
        .unwrap();
    let mut linked = false;
    for place in body
        .calls
        .iter()
        .filter_map(|call| call.destination.as_ref())
    {
        match place.base {
            StorageBase::Reservation(id) => {
                assert_eq!(
                    body.reservations[id.0].place.base,
                    StorageBase::Reservation(id)
                );
            }
            StorageBase::Attached(id) => {
                let r = &body.reservations[id.0];
                assert_eq!(r.place.base, StorageBase::Attached(id));
                linked |= r
                    .holder
                    .as_ref()
                    .is_some_and(|h| h.base == StorageBase::Result && h.offset > 0);
            }
            _ => {}
        }
    }
    assert!(linked, "expected a linked component in the nested result");
}

#[test]
fn composite_replacement_uses_distinct_linked_storage_without_live_inline_overlap() {
    let mut p = typed(
        "struct Leaf{new(){}}struct Holder{leaf:Leaf;new(){self.leaf=Leaf::new();self.leaf=Leaf::new();}}fn run(){let item=Holder::new();}",
    );
    let ownership = p.ownership_resource().unwrap();
    MemoryPlanner::new().plan(&mut p).unwrap();
    let memory = p.memory().unwrap();
    assert!(std::ptr::eq(p.ownership().unwrap(), ownership.as_ref()));
    assert!(memory.bodies().any(|b| {
        b.reservations
            .iter()
            .any(|r| r.owner.is_some() && matches!(r.kind, ReservationKind::Linked { .. })
                && b.owned_bindings.iter().any(|binding| binding.reservation == r.id))
    }));
    assert!(memory.bodies().any(|b| {
        b.reservations
            .iter()
            .any(|r| r.holder.is_some() && matches!(r.place.base, StorageBase::Attached(_)))
    }));
}

#[test]
fn cancellation_settles_storage_for_every_completed_destruction_path() {
    let mut p = typed("async fn work(){let value=1;yield;}fn run(){let task=work();}");
    let ownership = p.ownership_resource().unwrap();
    MemoryPlanner::new().plan(&mut p).unwrap();
    let info = p.memory().unwrap();
    assert!(std::ptr::eq(p.ownership().unwrap(), ownership.as_ref()));
    let mut checked = 0;
    for plan in info.bodies() {
        let proof = &ownership.body(&plan.key).unwrap().proof;
        let mut outcomes = plan.cancellations.iter();
        for (suspension, saved) in proof.suspensions.iter().enumerate() {
            for outcome in 0..saved.endings.len() {
                let cancel = outcomes.next().unwrap();
                assert_eq!((cancel.suspension, cancel.outcome), (suspension, outcome));
                assert!(
                    cancel
                        .events
                        .iter()
                        .all(|e| matches!(e, MemoryEvent::Release(_) | MemoryEvent::Reset { .. }))
                );
                if !saved.destruction.is_empty() {
                    checked += 1;
                }
            }
        }
        assert!(outcomes.next().is_none());
    }
    assert!(checked > 0);
}

#[test]
fn sequence_fields_have_saved_types_empty_initialization_and_element_finalizers() {
    let p = typed("struct Bytes{data:[u8];new(){}}fn run(){let b=Bytes::new();}");
    let sequence = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Sequence(_)))
        .unwrap()
        .0;
    assert!(
        p.node_ids()
            .any(|id| p.node(id).unwrap().as_any().is::<ast::SequenceType>())
    );
    let info = p.ownership().unwrap();
    assert!(
        info.bodies()
            .flat_map(|b| b.proof.all_regional_actions())
            .any(|(_, a)| a.ty == sequence
                && a.kind == crate::ownership::ActionKind::InitializeSequence)
    );
    assert!(
        info.bodies()
            .flat_map(|b| b.proof.all_regional_actions())
            .any(|(_, a)| a.ty == sequence
                && a.kind == crate::ownership::ActionKind::FinalizeElements)
    );
    assert!(
        info.effects()
            .finalizer(sequence)
            .unwrap()
            .element
            .is_some()
    );
}

#[test]
fn sequence_generic_inference_and_marker_propagation_use_element_types() {
    typed(
        "#(type:T)fn identity(value:[T])[T] #(return: value) {return value;}fn run(value:[i64]){let result=identity(value);}",
    );
    typed("#(type:T)struct Vector{data:[T];new(){}}fn run(){let value=Vector<u8>::new();}");
    let p = typed(
        "struct Local:!send{}struct Box{data:[Local];new(){}}fn run(){let value=Box::new();}",
    );
    let seq = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Sequence(_)))
        .unwrap()
        .0;
    assert!(matches!(
        p.send_types().status(seq),
        Some(crate::types::SendStatus::NotSend { .. })
    ));
}

#[test]
fn sequence_region_uses_global_capacity_and_is_reserved_separately() {
    let p = planned(
        "#(datastack:size=1M,region_size=4K)struct Bytes{data:[u8];new(){}}fn run(){let b=Bytes::new();}",
    );
    let info = p.memory().unwrap();
    let run = info
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    assert_eq!(run.regions.len(), 1);
    let region = &run.regions[0];
    assert_eq!(
        run.reservations[region.reservation.0].size.fixed(),
        Some(4096)
    );
    assert_eq!(
        info.layouts
            .iter()
            .find(|(_, l)| l.kind == LayoutKind::Sequence)
            .unwrap()
            .1
            .layout
            .size,
        16
    );
    assert!(matches!(
        run.reservations[region.reservation.0].place.base,
        StorageBase::Reservation(_)
    ));
    assert!(
        run.steps
            .iter()
            .flat_map(|s| &s.events)
            .any(|e| matches!(e, MemoryEvent::Reserve(id) if run.reservations[id.0].kind!=ReservationKind::Value))
    );
    assert!(
        run.steps
            .iter()
            .flat_map(|s| &s.events)
            .any(|e| matches!(e, MemoryEvent::Release(id) if run.reservations[id.0].kind!=ReservationKind::Value))
    );
}

#[test]
fn sequence_regions_select_nearest_block_and_preserve_inner_callee_policy() {
    let p = planned(
        "#(datastack:region_size=4K)struct Bytes{data:[u8];new(){}}fn run(){let a=Bytes::new();#(stack_region:max_size=8K){let b=Bytes::new();#(stack_region:max_size=2K){let c=Bytes::new();}}}",
    );
    let run = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    let sizes: BTreeSet<_> = run
        .regions
        .iter()
        .map(|r| run.reservations[r.reservation.0].size.fixed().unwrap())
        .collect();
    assert_eq!(sizes, BTreeSet::from([2048, 4096, 8192]));
    let p = planned(
        "#(datastack:region_size=4K)struct Bytes{data:[u8];new(){}}fn make()Bytes{#(stack_region:max_size=8K){return Bytes::new();}}fn run(){let b=make();}",
    );
    let run = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "run")
        })
        .unwrap();
    assert!(
        run.regions
            .iter()
            .all(|r| run.reservations[r.reservation.0].size.fixed() == Some(8192))
    );
}

#[test]
fn multiple_unsized_fields_get_independent_regions_and_transfers_reuse_them() {
    let p = planned(
        "#(datastack:region_size=2K)struct Pair{first:[u8];second:[u8];new(){}}fn run(){let a=Pair::new();let b=a;{let c:=b;}}",
    );
    let run = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    assert_eq!(run.regions.len(), 2);
    assert_ne!(run.regions[0].descriptor, run.regions[1].descriptor);
    assert!(
        run.regions
            .iter()
            .all(|r| run.reservations[r.reservation.0].size.fixed() == Some(2048))
    );
    let p = planned("struct Bytes{data:[u8];}fn run(value:Bytes){let b:=value;}");
    assert!(p.memory().unwrap().bodies().all(|b| b.regions.is_empty()));
}

#[test]
fn region_policy_errors_are_transactional_and_capacity_is_not_a_type_argument() {
    let mut p = typed("struct Bytes{data:[u8];new(){}}fn run(){let b=Bytes::new();}");
    assert!(matches!(
        MemoryPlanner::new().plan(&mut p).unwrap_err()[0].kind,
        MemoryErrorKind::RegionCapacityRequired(_)
    ));
    assert!(!p.has_memory_plan());
    let mut p = typed("#(datastack:region_size=18446744073709551615G)fn run(){}");
    assert_eq!(
        MemoryPlanner::new().plan(&mut p).unwrap_err()[0].kind,
        MemoryErrorKind::Overflow
    );
    let mut p = typed("#(datastack:region_size=1K,region_size=2K)fn run(){}");
    assert!(matches!(
        MemoryPlanner::new().plan(&mut p).unwrap_err()[0].kind,
        MemoryErrorKind::InvalidConfiguration(_)
    ));
}

#[test]
fn backing_region_events_execute_as_whole_exclusive_reservations() {
    let p = planned(
        "#(datastack:size=8K,region_size=1K)struct Pair{a:[u8];b:[u8];new(){}}fn run(){let value=Pair::new();}",
    );
    let info = p.memory().unwrap();
    let plan = info
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    let mut model = CursorModel::new(8192);
    let mut marks = BTreeMap::new();
    let mut instances = BTreeMap::new();

    let mut apply = |events: &[MemoryEvent]| {
        for event in events {
            match *event {
                MemoryEvent::Enter(scope) => {
                    marks.insert(scope, model.enter());
                }
                MemoryEvent::Reserve(id) => {
                    instances.insert(
                        id,
                        model
                            .reserve_record(&plan.reservations[id.0], None)
                            .unwrap(),
                    );
                }
                MemoryEvent::Release(id) => {
                    model.release(instances.remove(&id).unwrap()).unwrap();
                }
                MemoryEvent::Reset { scope, .. } => {
                    model.reset(marks[&scope]).unwrap();
                }
                _ => {}
            }
        }
    };
    apply(&plan.entry);
    // This straight-line source executes each local CFG point once. Nested
    // callable witnesses describe their own workspace, not a second invocation.
    let mut visited = BTreeSet::new();
    for step in &plan.steps {
        let loc = &step.location;
        if loc.calls.is_empty()
            && loc.body == plan.key
            && visited.insert((loc.block, loc.instruction))
        {
            apply(&step.events);
        }
    }
    assert!(instances.is_empty());
    assert_eq!(model.cursor, 0);
}

#[test]
fn sequence_region_output_templates_and_block_creation_preserve_capacity() {
    let p = planned(
        "struct Bytes{data:[u8];new(){}}fn run(){#(stack_region:max_size=2K){let value=Bytes::new();}}",
    );
    let info = p.memory().unwrap();
    let constructor = info
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
        })
        .unwrap();
    assert!(constructor.regions.iter().all(|r| matches!(
        constructor.reservations[r.reservation.0].place.base,
        StorageBase::Attached(_)
    ) && matches!(
        constructor.reservations[r.reservation.0].size,
        AddressSize::Capacity(RegionCapacity::Inherited { fallback: None })
    )));
    let run = info
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    assert!(
        run.regions
            .iter()
            .all(|r| run.reservations[r.reservation.0].size.fixed() == Some(2048))
    );
    assert_eq!(
        p.types()
            .iter()
            .filter(|(_, t)| matches!(t, Type::Sequence(_)))
            .count(),
        1
    );
}

#[test]
fn nested_sequence_storage_and_generic_regions_keep_one_region_per_actual_field() {
    let p = planned(
        "#(datastack:region_size=2K)struct Bytes{data:[u8];new(){}}struct Packet{payload:Bytes;new(){self.payload=Bytes::new();}}fn run(){let packet=Packet::new();}",
    );
    let run = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    assert_eq!(run.regions.len(), 1);
    let p = planned(
        "#(datastack:region_size=2K)#(type:T)struct Vector{data:[T];new(){}}fn run(){let value=Vector<u16>::new();}",
    );
    let run = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| {
            p.node(b.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    assert_eq!(run.regions.len(), 1);
    assert!(matches!(
        p.types().get(run.regions[0].element),
        Some(Type::Builtin(ast::BuiltinTypeKind::U16))
    ));
}

#[test]
fn sequence_type_does_not_accept_fixed_array_spelling() {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new("[u8;16]");
    assert!(
        crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
            .parse_production("TYPE")
            .is_err()
    );
}

#[test]
fn sequence_creation_preserves_types_and_saved_resources_across_reruns() {
    let mut p = planned(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn run(){let value=Bytes::new();}",
    );
    let saved = p.clone();
    let original = p.ast().clone();
    let ty = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Sequence(_)))
        .unwrap()
        .0;
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert_eq!(p.ast(), &original);
    assert_eq!(p.types().get(ty), saved.types().get(ty));
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_memory_plan());
    assert!(saved.has_memory_plan());
}

#[test]
fn async_captures_and_new_persistent_regions_use_ordinary_storage_requirements() {
    planned(
        "struct Bytes{data:[u8];}async fn work(value:Bytes){yield;}fn run(value:Bytes){let task=work(value);}",
    );
    let mut p = typed(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}async fn work(){let value=Bytes::new();yield;}",
    );
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(
        p.memory()
            .unwrap()
            .bodies()
            .any(|b| b.regions.iter().any(|region| matches!(
                b.reservations[region.reservation.0].place.base,
                StorageBase::Attached(_)
            )))
    );
}

#[test]
fn sequence_bounds_check_region_overflow_before_construction_and_finalize_only_live_cells() {
    let mut cursor = CursorModel::new(128);
    let region = cursor.reserve_guarded(32, 8, 16).unwrap();
    let mut bounds = SequenceBounds::new(
        cursor.bounded_address(region).unwrap(),
        Layout { size: 16, align: 8 },
    )
    .unwrap();
    assert_eq!(bounds.capacity(), 2);
    assert_eq!(bounds.initialized(), 0);
    let first = bounds.next_offset(&cursor).unwrap();
    assert_eq!(bounds.initialized(), 0);
    cursor
        .access_address(cursor.bounded_address(region).unwrap(), first, 16, 8)
        .unwrap();
    bounds.commit_initialization(&cursor, first).unwrap();
    let second = bounds.next_offset(&cursor).unwrap();
    cursor
        .access_address(cursor.bounded_address(region).unwrap(), second, 16, 8)
        .unwrap();
    bounds.commit_initialization(&cursor, second).unwrap();
    assert_eq!(
        bounds.next_offset(&cursor),
        Err(SequenceBoundsError::RegionOverflow)
    );
    assert_eq!(bounds.initialized(), 2);
    let before = bounds.clone();
    assert_eq!(
        bounds.commit_removal(&cursor, 0),
        Err(SequenceBoundsError::InvalidCommit)
    );
    assert_eq!(bounds, before);
    bounds.commit_removal(&cursor, 1).unwrap();
    assert_eq!(bounds.next_offset(&cursor), Ok(16));
    bounds.commit_removal(&cursor, 0).unwrap();
    assert_eq!(bounds.initialized(), 0);
    let empty = cursor.reserve_guarded(0, 8, 8).unwrap();
    assert_eq!(
        SequenceBounds::new(
            cursor.bounded_address(empty).unwrap(),
            Layout { size: 8, align: 8 }
        )
        .unwrap()
        .next_offset(&cursor),
        Err(SequenceBoundsError::RegionOverflow)
    );
}

#[test]
fn internal_materialization_origins_keep_their_saved_construction_location() {
    let mut p = typed("const N:i64=3;fn main()i64{let value=N;return value;}");
    MemoryPlanner::new().plan(&mut p).unwrap();
    let plan = p
        .memory()
        .unwrap()
        .bodies()
        .find(|p| !p.returned.is_empty())
        .unwrap();
    for site in &plan.sites {
        let point = site.key.point.unwrap();
        let effects = p
            .ownership()
            .unwrap()
            .effects()
            .get(&site.key.body)
            .unwrap();
        let source = effects.graph.blocks[point.0.0].instructions[point.1].node;
        assert_eq!(site.key.node, source);
    }
    assert!(
        plan.sites
            .iter()
            .any(|s| s.key.kind == AllocationKind::Materialize)
    );
    assert!(
        plan.sites
            .iter()
            .any(|s| s.key.kind == AllocationKind::Copy)
    );
}

#[test]
fn extracting_an_input_payload_preserves_its_address_after_the_wrapper_ends() {
    let p = planned(concat!(
        "struct Item{n:i64;new(){self.n=2;}}enum Maybe{Some(Item),#(?)None}",
        "fn get(value:Item)Maybe #(return:value){return Maybe::Some(value);}",
        "fn extract(value:Item)Item #(return:value){let result=get(value)?.return(Item::new());return result;}",
        "fn main()i64{let item=Item::new();{let temporary=extract(item);temporary.n+=5;}let result=item.n;return result;}"
    ));
    let symbol = p.symbols().lookup(p.root_scope(), "extract").unwrap();
    let declaration = p.symbols().symbol(symbol).unwrap().declaration;
    let plan = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    let bases = plan
        .returned
        .values()
        .map(|p| p.base.clone())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        bases,
        BTreeSet::from([StorageBase::Input(0), StorageBase::Result])
    );
}

#[test]
fn conflicting_component_sources_keep_runtime_selection() {
    let p = planned(concat!(
        "struct Item{n:i64;new(){self.n=2;}}enum Maybe{Some(Item),None}",
        "fn get(flag:bool,a:Item,b:Item)Maybe #(return:a|b){",
        "if flag{return Maybe::Some(a);}return Maybe::Some(b);}",
        "fn run(flag:bool,a:Item,b:Item){let selected=get(flag,a,b);}"
    ));
    let symbol = p.symbols().lookup(p.root_scope(), "run").unwrap();
    let declaration = p.symbols().symbol(symbol).unwrap().declaration;
    let plan = p.memory().unwrap().bodies().find(|b| b.key.declaration == declaration).unwrap();
    let mut checked = 0;
    for link in p.ownership().unwrap().call_bindings().filter(|link| link.call.caller == plan.key) {
        for row in link.output_regions.iter().filter(|row| row.path.len() == 1) {
            for (_, logical) in &row.logical_components {
                if let crate::ownership::BoundValue::Owned { storage, .. } = logical.value {
                    assert!(matches!(plan.place(storage).unwrap().base,
                        StorageBase::Projection(_, Component::Alternative(..))));
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 0);
}
