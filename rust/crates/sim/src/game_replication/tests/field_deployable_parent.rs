use super::*;
use crate::{
    game_combat::{BIOTIC_CANISTER, BIOTIC_FIELD_ENTITY, BioticField},
    script_init::ShotEvent,
    world::{Create, KEEP_MOVEMENT_ROTATION},
};

const OBSERVER: u32 = OWNER + 1;

#[derive(serde::Deserialize)]
struct Fixture {
    schema_version: u32,
    evidence: String,
    input: Input,
    expected: Expected,
}

#[derive(serde::Deserialize)]
struct Input {
    spawn_tick: u32,
    shot_frame: u32,
    confirm_tick: u32,
    open_tick: u32,
    feet: [f64; 3],
    team: u8,
}

#[derive(serde::Deserialize)]
struct Expected {
    observer_position: [f64; 3],
    healing_centre: [f64; 3],
    component_indices: Vec<u32>,
}

fn field_graphs() -> Arc<crate::script_graph::GraphStore> {
    let definition = format!("0x{BIOTIC_FIELD_ENTITY:016X}");
    let schema = serde_json::json!({
        "version": 1, "missing": [], "bodies": {}, "graphs": [],
        "entities": {
            definition.clone(): {
                "name": "Synthetic field", "weapons": [], "graphs": [],
                "components": ["STUPetComponent", "STUTargetTagComponent", "STU_50BA775C"]
            }
        },
        "entity_mirror_components": {definition: [true, false]}
    });
    Arc::new(
        crate::script_graph::GraphStore::from_json(&serde_json::to_vec(&schema).unwrap()).unwrap(),
    )
}

fn field_create(world: &WorldDelivery) -> (u32, &Create) {
    let mut creates = world
        .queued
        .iter()
        .filter_map(|record| match &record.update.operation {
            Some(Operation::Create(create)) if create.definition == BIOTIC_FIELD_ENTITY => {
                Some((record.update.entity, create.as_ref()))
            }
            _ => None,
        });
    let create = creates.next().expect("the field create is queued");
    assert!(creates.next().is_none(), "one create for one field");
    create
}

#[test]
fn field_create_names_the_canister_only_to_its_shooter() {
    let case: Fixture = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/field-deployable-viewer-parent-v1.json"
    ))
    .unwrap();
    assert_eq!(case.schema_version, 1);
    assert_eq!(case.evidence, "synthetic-rust");
    let input = case.input;

    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation.set_script_graphs(field_graphs(), 1);
    let mut shooter = WorldDelivery::new(OWNER);
    let mut observer = WorldDelivery::new(OBSERVER);
    shooter.started = Some(input.spawn_tick);
    observer.started = Some(input.spawn_tick);
    activate_script(&mut shooter, &mut simulation, id, SOLDIER, Arc::default());

    let leases = ProjectileLeases::new(0, input.spawn_tick, [BIOTIC_CANISTER]).unwrap();
    let canister = leases.entity(BIOTIC_CANISTER, input.shot_frame, 0).unwrap();
    let mut projectiles = OwnerProjectiles::new(id.entity, leases);
    let token = projectiles
        .admit(
            ShotEvent {
                entity: id.entity,
                instance: 1,
                graph: 42,
                raw_state: 0,
                frame: input.shot_frame,
                time_ms: u64::from(input.shot_frame) * FRAME_MS,
                activation: 1,
                activation_ms: u64::from(input.shot_frame) * FRAME_MS,
                ordinal: 0,
            },
            BIOTIC_CANISTER,
            BioticField::BOUND,
        )
        .unwrap();
    let confirmation = projectiles.advance(input.confirm_tick);
    shooter.body_script.as_mut().unwrap().projectiles = Some(projectiles);
    shooter.queue_projectiles(id, confirmation).unwrap();
    shooter.created.insert(id.entity);
    shooter.bound = Some(id);
    let confirmed = Arc::clone(&shooter.queued[0]);
    shooter.sent(&[0]);
    shooter.acknowledge(outcome(confirmed, true), Duration::ZERO);

    let field = BioticField::with_entities(input.feet, BIOTIC_CANISTER, BIOTIC_FIELD_ENTITY);
    assert_eq!(field.centre(), case.expected.healing_centre);
    simulation
        .player_body_mut(id)
        .unwrap()
        .fields
        .push((token, field));
    simulation.player_body_mut(id).unwrap().team = input.team;
    for tick in input.confirm_tick..=input.open_tick {
        shooter.advance_fields(&mut simulation, tick).unwrap();
    }
    for record in simulation.take_created() {
        shooter.create_bot(record.clone());
        observer.create_bot(record);
    }

    let (own_entity, own) = field_create(&shooter);
    assert_eq!(own.movement_parent, Some(canister));
    assert_eq!(own.position, [0.0; 3]);
    assert_eq!(own.rotation, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(own.frame_lead, Some(0));
    let movement = own.movement.as_ref().unwrap();
    assert_eq!(movement.position, [0.0; 3]);
    assert_eq!(movement.flags, KEEP_MOVEMENT_ROTATION);

    let affiliation = [
        crate::match_scene::team_filter_component(input.team, 0).unwrap(),
        crate::world::Component {
            index: 72,
            fields: vec![Some(crate::world::ComponentValue::Entity(OWNER))],
        },
    ];
    assert_eq!(
        own.components
            .iter()
            .map(|component| component.index as u32)
            .collect::<Vec<_>>(),
        case.expected.component_indices
    );
    assert_eq!(own.components, affiliation);

    let expected = case.expected.observer_position;
    let assert_placed = |create: &Create| {
        assert_eq!(
            create.movement_parent, None,
            "only the shooter's connection knows canister {canister:08X}"
        );
        assert_eq!(create.position, expected.map(|axis| axis as f32));
        assert_eq!(create.movement.as_ref().unwrap().position, expected);
        assert_eq!(create.components, affiliation);
    };
    let (seen_entity, seen) = field_create(&observer);
    assert_eq!(seen_entity, own_entity);
    assert_placed(seen);

    let late = simulation.initial_creates().unwrap();
    let late = late
        .iter()
        .find(|update| update.entity == own_entity)
        .expect("a late observer receives the open field");
    let Some(Operation::Create(late)) = &late.operation else {
        panic!("expected a field create");
    };
    assert_placed(late);
}
