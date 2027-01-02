use super::*;

pub(in crate::game_combat) struct LandingController {
    wire: u32,
    spawned_tick: u32,
}

#[cfg(test)]
impl LandingController {
    pub(super) fn from_parts(wire: u32, spawned_tick: u32) -> Self {
        Self { wire, spawned_tick }
    }
}

impl RoomSimulation {
    pub(in crate::game_combat) fn initial_deployable_creates(
        &self,
    ) -> impl Iterator<Item = EntityUpdate> + '_ {
        let pets = self.iter_pets().filter_map(|(wire, pet)| {
            if pet
                .vitals
                .as_ref()
                .is_some_and(|vitals| vitals.death().is_some())
            {
                return None;
            }
            pet.create(wire)
        });
        let deployables = self.iter_deployables().filter_map(|(wire, deployable)| {
            if deployable.native_projectile_token.is_some()
                || deployable
                    .vitals
                    .as_ref()
                    .is_some_and(|vitals| vitals.death().is_some())
            {
                return None;
            }
            entity_create_update_ext(
                wire,
                deployable.team,
                0,
                deployable.definition,
                None,
                deployable.position,
                deployable.yaw,
                None,
                deployable.vitals.as_ref(),
                deployable.create_components,
                deployable.pet_owner,
                deployable.with_create_movement,
            )
        });
        pets.chain(deployables)
    }

    pub fn published_pet_movements(&self) -> impl Iterator<Item = EntityUpdate> + '_ {
        self.iter_pets()
            .filter(|(_, pet)| {
                pet.published_movement
                    && !pet.hidden_by_script
                    && (pet.attach.is_none() || pet.relative_model_pose.is_some())
            })
            .map(|(entity, pet)| EntityUpdate {
                entity,
                movement: Some(pet.presentation_movement()),
                ..EntityUpdate::default()
            })
            .chain(self.iter_deployables().filter_map(|(entity, dep)| {
                let heading = self.world.get::<sentry::SentryHeading>(dep.ecs_entity)?.0;
                Some(EntityUpdate {
                    entity,
                    movement: Some(Movement {
                        position: dep.position,
                        yaw: heading.yaw,
                        ..Movement::default()
                    }),
                    ..EntityUpdate::default()
                })
            }))
    }

    /// Whether `entity` is an unattached, moving pet owned or created by this player.
    pub fn is_player_owned_moving_pet(
        &self,
        entity: u32,
        owner_body: u32,
        owner_entity: u32,
    ) -> bool {
        self.iter_pets().any(|(pet_entity, pet)| {
            pet_entity == entity
                && pet.published_movement
                && !pet.hidden_by_script
                && pet.attach.is_none()
                && (pet.owner == owner_body
                    || pet.owner == owner_entity
                    || pet
                        .authored_owner
                        .is_some_and(|authored| authored == owner_body || authored == owner_entity))
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn proximity_readout(&self) -> Vec<Json> {
        self.iter_deployables()
            .filter_map(|(_, dep)| {
                let p = dep.proximity.as_ref()?;
                Some(serde_json::json!({"arm":p.arm_ticks,"health":p.health,
                "trigger":p.trigger_radius,"damage_radius":p.damage_radius,
                "damage":p.hit.amount,"loadout":p.hit.loadout,"lifetime":p.lifetime,
                "unit_x_impulse":p.impulse.as_ref().and_then(|force| force.radial_delta([1.0, 0.0], p.damage_radius * 0.5, true, 1.0))}))
            })
            .collect()
    }

    /// A new observer needs the current health and transform even after the spawn tick.
    #[cfg(test)]
    pub fn deployable_creates(&self) -> impl Iterator<Item = EntityUpdate> + '_ {
        self.iter_deployables().filter_map(|(entity, dep)| {
            if dep.native_projectile_token.is_some() {
                return None;
            }
            entity_create_update_ext(
                entity,
                dep.team,
                0,
                dep.definition,
                None,
                dep.position,
                dep.yaw,
                None,
                dep.vitals.as_ref(),
                dep.create_components,
                dep.pet_owner,
                dep.with_create_movement,
            )
        })
    }

    pub fn deployable_baselines(
        &self,
    ) -> impl Iterator<Item = &crate::script_snapshot_wire::StaticSceneBaseline> {
        self.iter_deployables()
            .filter_map(|(_, dep)| dep.observer_baseline.as_ref())
    }

    /// The shared authored idle baseline of one deployed mine actor, by its
    /// room actor wire. Delivery re-keys it per viewer.
    pub fn mine_baseline(
        &self,
        wire: u32,
    ) -> Option<std::sync::Arc<crate::script_snapshot_wire::StaticSceneBaseline>> {
        crate::game_combat::mine_room::mine_baseline_ecs(&self.world, wire)
    }

    pub(in crate::game_combat) fn deployable_graphs(&self) -> Option<(Arc<GraphStore>, u64)> {
        self.config()
            .script_graphs
            .as_ref()
            .map(|(g, m)| (Arc::clone(g), *m))
            .or_else(|| {
                self.config()
                    .stock_bots
                    .as_ref()
                    .map(|c| (Arc::clone(&c.graphs), c.mode))
            })
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::game_combat) fn spawn_room_pet_with_native_pose(
        &mut self,
        owner: u32,
        team: u8,
        pet_id: u32,
        definition: u64,
        attach: Option<u32>,
        position: Vec3,
        yaw: i32,
        max_health: Option<f64>,
        local_offset: Option<Vec3>,
        tick: u32,
        pet_owner: Option<u32>,
        native_pose: Option<Movement>,
    ) {
        if self.actors_index().pet_entities.contains_key(&pet_id) {
            return;
        }
        let graphs_and_mode = self.deployable_graphs();
        let create_flags = resolve_entity_create_components(
            graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
            definition,
        );
        let entity_body_components = graphs_and_mode.as_ref().and_then(|(g, _)| {
            g.entity_body(definition)
                .or_else(|| g.bodies().get(&definition))
                .map(|b| b.components.clone())
        });
        let actor_flags = if graphs_and_mode
            .as_ref()
            .and_then(|(g, _)| {
                g.entity_body(definition)
                    .or_else(|| g.bodies().get(&definition))
            })
            .is_some_and(|b| b.hero.is_some())
        {
            HERO_BIT
        } else {
            0
        };
        // Solid mover-driven deployables (`STUContactSetComponent` + `STUPetComponent`
        // + mover/physics) must never be parented to the owner body; they spawn in
        // world space with Component 72 (`pet_owner`) and `WITH_MOVEMENT`.
        let (attach, local_offset) = if create_flags.forbids_parent_attachment() {
            (None, None)
        } else {
            (attach, local_offset)
        };
        let owner_component = create_flags.has_pet;
        let with_create_movement = create_flags.requires_create_movement();
        let effective_pet_owner = owner_component.then_some(pet_owner.unwrap_or(owner));
        let solid_wall_candidate = attach.is_none()
            && entity_body_components.as_ref().is_some_and(|c| {
                c.contains(crate::schema::classes::DEPLOYABLE_SPAWN_MARKER)
                    && c.contains("STUHealthComponent")
                    && c.contains("STUPetComponent")
                    && !c.contains("STUWeaponComponent")
                    && !c.contains("STUProjectileVisualComponent")
                    && !create_flags.has_character_mover
            });
        // OpenWatch provenance: `internal/game/entities/entities.go` `keepPets` /
        // `petsFull` (`STUPetComponent.m_maxNumPetsThisType`): a single-slot barrier
        // pet replaces its caster's prior living instance without duplicating it,
        // and duplicate triggers within the same cast tick are idempotent.
        let single_slot_barrier = !solid_wall_candidate
            && !create_flags.has_character_mover
            && entity_body_components.as_ref().is_some_and(|components| {
                components.contains("STUPetComponent")
                    && components.contains("STUHealthComponent")
                    && (attach.is_some()
                        || components.contains("STUContactSetComponent")
                        || graphs_and_mode
                            .as_ref()
                            .and_then(|(g, _)| {
                                g.entity_body(definition)
                                    .or_else(|| g.bodies().get(&definition))
                            })
                            .is_some_and(|b| b.raycast_receiver.is_some()))
                    && !components.contains("STUProjectileVisualComponent")
                    && !components.contains("STUWeaponComponent")
            });
        if single_slot_barrier
            && self.iter_pets().any(|(_, pet)| {
                pet.owner == owner
                    && pet.team == team
                    && pet.definition == definition
                    && pet.attach == attach
                    && pet.is_barrier
                    && pet.spawned_tick == tick
                    && same_cast_position(pet.position, position)
            })
        {
            return;
        }
        let (mut vitals, authored_body_vitals) = resolve_entity_vitals(
            graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
            definition,
            max_health,
        );
        let create_components = resolve_entity_mirror_components(
            graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
            definition,
            authored_body_vitals,
        );
        let ecs_entity = self.spawn_actor_subject(effective_pet_owner);
        let component = if let Some((graphs, mode)) = graphs_and_mode {
            let spatial_frame = self
                .spatial()
                .spatial_frame
                .as_ref()
                .map(|(_, f)| Arc::clone(f));
            self.start_entity_vm_ecs(
                ecs_entity,
                graphs,
                mode,
                pet_id,
                owner,
                team,
                definition,
                position,
                tick,
                spatial_frame,
                None,
                false,
                vitals.as_ref(),
            )
            .unwrap_or_else(|error| {
                self.record_diagnostic(format!("pet {pet_id} startup: {error}"));
                None
            })
        } else {
            None
        };
        // If the entity's retail StateScript added a health pool at start (e.g. `STUStatescriptStateHealthPool`),
        // adopt those vitals directly; otherwise seed `ScriptVitalsComponent` from `vitals`.
        if let Some(mut sv) = self
            .world
            .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(ecs_entity)
        {
            if sv.vitals.maximum() > 0.0 && vitals.is_none() {
                vitals = Some(sv.vitals.clone());
            } else if let Some(ref v) = vitals {
                sv.vitals = v.clone();
            }
        }
        let hidden_by_script = component
            .as_ref()
            .zip(self.deployable_graphs())
            .is_some_and(|(comp, (graphs, _))| {
                let mut host =
                    crate::room_script_world::RoomScriptWorld::new(&mut self.world, ecs_entity);
                pet_model_attachment::evaluate_pet_script_controls(comp, &graphs, &mut host)
                    .is_some_and(|(hidden, ..)| hidden)
            });
        let mut position = position;
        if attach.is_none() && with_create_movement {
            let orbit_clearance = component
                .as_ref()
                .and_then(|comp| comp.active_camera_orbit())
                .filter(|orbit| orbit.ground_collision_lift && orbit.vertical_clearance.is_finite())
                .map_or(0.0, |orbit| orbit.vertical_clearance.max(0.0));
            let probe = [position[0], position[1] + 1.0, position[2]];
            let site = crate::script_init::Site {
                entity: pet_id,
                instance: 0,
                graph: 0,
                node: None,
            };
            if let Some(distance) = self.spatial().spatial_frame.as_ref().and_then(|(_, f)| {
                f.ray_cast(site, 0, probe, [0.0, -1.0, 0.0], 3.0)
                    .flatten()
                    .map(|hit| hit.distance)
            }) {
                let floor_y = probe[1] - distance + orbit_clearance;
                if position[1] < floor_y {
                    position[1] = floor_y;
                }
            }
        }
        let Some(mut update) = entity_create_update_ext(
            pet_id,
            team,
            actor_flags,
            definition,
            attach,
            position,
            yaw,
            local_offset,
            vitals.as_ref(),
            create_components,
            effective_pet_owner,
            with_create_movement && !hidden_by_script,
        ) else {
            self.world.despawn(ecs_entity);
            return;
        };
        if hidden_by_script {
            if let Some(Operation::Create(create)) = &mut update.operation {
                create.flags &= !crate::world::WITH_TRANSFORM;
            }
        }
        if let Some(pose) = native_pose {
            if let Some(Operation::Create(create)) = &mut update.operation {
                create.movement = Some(pose);
                create.flags |= crate::world::WITH_MOVEMENT;
            }
        }
        self.apply_body_presentation(owner, definition, &mut update);
        let _max_hp = vitals.as_ref().map_or(0.0, Vitals::maximum);
        let receiver = self
            .deployable_graphs()
            .and_then(|(g, _)| receivers::ReceiverShape::from_definition(&g, definition));
        let solid_wall = attach.is_none()
            && entity_body_components.as_ref().is_some_and(|c| {
                c.contains(crate::schema::classes::DEPLOYABLE_SPAWN_MARKER)
                    && c.contains("STUHealthComponent")
                    && c.contains("STUPetComponent")
                    && !c.contains("STUWeaponComponent")
                    && !c.contains("STUProjectileVisualComponent")
                    && !create_flags.has_character_mover
            });
        let solid_wall_bounds = if solid_wall {
            receiver
                .as_ref()
                .and_then(|r| r.local_bounds())
                .map(|(min, max)| {
                    (
                        [
                            ((max[0] - min[0]) * 0.5) as f32,
                            ((max[1] - min[1]) * 0.5) as f32,
                            ((max[2] - min[2]) * 0.5) as f32,
                        ],
                        (min[1] + max[1]) * 0.5,
                    )
                })
                .or_else(|| {
                    let (graphs, _) = self.deployable_graphs()?;
                    let [radius, height] = graphs
                        .entity_body(definition)
                        .or_else(|| graphs.bodies().get(&definition))?
                        .mover_capsule?;
                    Some((
                        [radius as f32, (height * 0.5) as f32, radius as f32],
                        height * 0.5,
                    ))
                })
        } else {
            None
        };
        let graphs_for_role = self.deployable_graphs();
        let (autonomous_kind, is_barrier) = classify_pet_role(
            graphs_for_role.as_ref().map(|(g, _)| g.as_ref()),
            definition,
            attach,
            solid_wall,
            receiver.is_some(),
            component.is_some(),
        );
        // A single-slot barrier pet replaces its caster's prior living instance.
        // Only retire it once the replacement has been admitted.
        // Wall columns and paired mover pads keep their own lifecycles.
        if is_barrier && single_slot_barrier {
            let replaced: Vec<_> = self
                .iter_pets()
                .filter(|(_, pet)| {
                    pet.owner == owner
                        && pet.team == team
                        && pet.definition == definition
                        && pet.attach == attach
                        && pet.is_barrier
                })
                .map(|(wire, _)| wire)
                .collect();
            for wire in replaced {
                self.despawn_room_pet(wire);
            }
        }
        let charge_ticks = if autonomous_kind == Some(AutonomousPetKind::ChargingCompanion) {
            186
        } else {
            0
        };
        self.insert_pet_entity(
            pet_id,
            RoomPet {
                authored_owner: pet_owner,
                owner_component,
                actor_flags,
                owner,
                ecs_entity,
                team,
                definition,
                attach,
                local_offset,
                position,
                velocity: [0.0; 3],
                yaw,
                pitch: native_pose.map_or(0, |pose| pose.pitch),
                vitals,
                create_components,
                with_create_movement,
                published_movement: false,
                hidden_by_script,
                stage_pose_reveal_frame: None,
                solid_wall,
                solid_wall_bounds,
                parent_pet: None,
                ai_fire_cooldown: 16,
                charge_ticks,
                autonomous_kind,
                is_barrier,
                receiver,
                control_mover: None,
                control_frame_offset: None,
                relative_model_pose: None,
                spawn_model_pose: native_pose,
                component,
                spawned_tick: tick,
                retirement_requested: false,
            },
        );
        self.events_mut().created.push(update);
    }

    /// Retain an unpossessed `.003` entity (e.g. D.Va's ejected MEKA running `0x0b2f`)
    /// as a room-authoritative `RoomPet` carrying its live StateScript `Component`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn retain_unpossessed_entity_pet(
        &mut self,
        owner: u32,
        hero: u64,
        team: u8,
        definition: u64,
        position: Vec3,
        velocity: Vec3,
        yaw: i32,
        mut component: Component,
        tick: u32,
    ) {
        let pet_id = next_pet_wire_id();
        component.rebind_owner(pet_id);
        let graphs_and_mode = self.deployable_graphs();
        let create_flags = resolve_entity_create_components(
            graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
            definition,
        );
        let owner_component = true;
        let with_create_movement = create_flags.requires_create_movement();
        let effective_pet_owner = Some(owner);
        let (vitals, authored_body_vitals) = resolve_entity_vitals(
            graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
            definition,
            None,
        );
        let create_components = resolve_entity_mirror_components(
            graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
            definition,
            authored_body_vitals,
        );
        let actor_flags = if graphs_and_mode
            .as_ref()
            .and_then(|(g, _)| {
                g.entity_body(definition)
                    .or_else(|| g.bodies().get(&definition))
            })
            .is_some_and(|b| b.hero.is_some())
        {
            HERO_BIT
        } else {
            0
        };
        let Some(mut update) = entity_create_update_ext(
            pet_id,
            team,
            actor_flags,
            definition,
            None,
            position,
            yaw,
            None,
            vitals.as_ref(),
            create_components,
            effective_pet_owner,
            with_create_movement,
        ) else {
            return;
        };
        self.apply_body_presentation(owner, definition, &mut update);
        let ecs_entity = self.world.spawn_empty().id();
        if let Some((graphs, mode)) = graphs_and_mode {
            let mut env =
                crate::room_script_world::components::ScriptEnvResource::new(graphs, mode);
            env.spatial_frame = self
                .spatial()
                .spatial_frame
                .as_ref()
                .map(|(_, f)| Arc::clone(f));
            env.frame = tick;
            env.free_for_all = self.config().free_for_all;
            self.world.insert_resource(env);
        }
        self.world.entity_mut(ecs_entity).insert((
            crate::room_script_world::components::ScriptSubjectComponent {
                entity: pet_id,
                controller: 0,
                owner,
                hero,
                body_definition: definition,
                team: Some(team),
                body_filter: 0,
                pool_types_known: true,
                dead: false,
                placement_graphs: Vec::new(),
                in_transfer_startup: false,
                controller_on_fire: false,
                voice_variant_counter: 0,
                voice_cooldowns: std::collections::BTreeMap::new(),
            },
            crate::room_script_world::components::ScriptPoseComponent {
                position,
                ..Default::default()
            },
            crate::room_script_world::components::ScriptVitalsComponent {
                vitals: vitals.clone().unwrap_or_else(|| Vitals::new(0.0, 0.0, 0.0)),
                death_source: None,
            },
            crate::room_script_world::components::ScriptRequestsOutboxComponent::default(),
        ));
        if let Some(pet_owner) = effective_pet_owner {
            self.world.entity_mut(ecs_entity).insert(
                crate::room_script_world::components::AuthoredPetOwner(pet_owner),
            );
        }
        let glide_vel = if velocity[0].hypot(velocity[2]) > 0.5 {
            velocity
        } else {
            [0.0; 3]
        };
        self.insert_pet_entity(
            pet_id,
            RoomPet {
                authored_owner: None,
                owner_component,
                actor_flags,
                owner,
                ecs_entity,
                team,
                definition,
                attach: None,
                local_offset: None,
                position,
                velocity: glide_vel,
                yaw,
                pitch: 0,
                vitals,
                create_components,
                with_create_movement,
                published_movement: glide_vel != [0.0; 3],
                hidden_by_script: false,
                stage_pose_reveal_frame: None,
                solid_wall: false,
                solid_wall_bounds: None,
                parent_pet: None,
                ai_fire_cooldown: 0,
                charge_ticks: 0,
                autonomous_kind: None,
                is_barrier: true,
                receiver: self
                    .deployable_graphs()
                    .and_then(|(g, _)| receivers::ReceiverShape::from_definition(&g, definition)),
                control_mover: None,
                control_frame_offset: None,
                relative_model_pose: None,
                spawn_model_pose: None,
                component: Some(component),
                spawned_tick: tick,
                retirement_requested: false,
            },
        );
        self.events_mut().created.push(update);
    }

    #[cfg(test)]
    pub(crate) fn spawn_impact_deployable(
        &mut self,
        owner: u32,
        team: u8,
        spawn: ImpactSpawn,
        position: Vec3,
        yaw: i32,
        tick: u32,
    ) {
        self.spawn_impact_deployable_with_normal(
            owner, team, spawn, position, yaw, None, tick, None,
        );
    }

    pub(in crate::game_combat) fn landing_controller(
        &self,
        wire: u32,
        token: crate::game_projectiles::ProjectileToken,
    ) -> Option<LandingController> {
        let dep = self.deployable(wire)?;
        (dep.native_projectile_token == Some(token)
            && !dep.retirement_requested
            && !dep.projectile_controller_stopped
            && dep.pull.is_none()
            && dep.fuse.is_none()
            && dep.vitals.as_ref().is_none_or(|v| v.death().is_none()))
        .then_some(LandingController {
            wire,
            spawned_tick: dep.spawned_tick,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::game_combat) fn spawn_impact_deployable_with_normal(
        &mut self,
        owner: u32,
        team: u8,
        spawn: ImpactSpawn,
        position: Vec3,
        yaw: i32,
        normal: Option<Vec3>,
        tick: u32,
        controller: Option<LandingController>,
    ) {
        if !valid_entity_create(spawn.definition, position)
            || controller.as_ref().is_some_and(|source| {
                normal.is_none()
                    || self.deployable(source.wire).is_some()
                    || !self
                        .actors_index()
                        .retired_entity_ids
                        .contains(&source.wire)
                    || self
                        .actors_index()
                        .landed_controllers
                        .contains(&(source.wire, source.spawned_tick))
            })
        {
            return;
        }
        let entity = next_deployable_wire_id();
        let graphs_and_mode = self.deployable_graphs();
        let body = graphs_and_mode
            .as_ref()
            .and_then(|(graphs, _)| graphs.persistent_projectile(spawn.definition));
        let proximity = graphs_and_mode.as_ref().and_then(|(graphs, mode)| {
            let hero = self
                .actors_index()
                .players_by_wire
                .get(&owner)
                .and_then(|&e| self.world.get::<super::PlayerBodyState>(e))
                .map_or(0, |p| p.hero);
            // Creation-time random operands use the original component's
            // stream. Arming and expiration still start on terrain contact.
            let (origin, frame) = controller
                .as_ref()
                .map_or((entity, tick), |source| (source.wire, source.spawned_tick));
            proximity::Proximity::from_definition(
                body?,
                proximity::Inputs {
                    entity: origin,
                    creator: owner,
                    frame: self
                        .spatial()
                        .spatial_frame
                        .as_ref()
                        .map(|(_, f)| f.as_ref()),
                    rules: graphs,
                    mode: *mode,
                    hero,
                    tick: frame,
                },
            )
        });
        // A retired controller already ran its creation script. If the
        // landing profile cannot be resolved, never start that VM again.
        if controller.is_some() && proximity.is_none() {
            return;
        }
        let (mut vitals, authored_body_vitals) = resolve_entity_vitals(
            graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
            spawn.definition,
            proximity.as_ref().map(|p| p.health),
        );
        let supported = body.map(|body| &body.components).map_or_else(
            || {
                resolve_entity_mirror_components(
                    graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
                    spawn.definition,
                    authored_body_vitals,
                )
            },
            |components| {
                (
                    components.contains("STUTargetTagComponent"),
                    components.contains("STUHealthComponent"),
                )
            },
        );
        let create_flags = resolve_entity_create_components(
            graphs_and_mode.as_ref().map(|(g, _)| g.as_ref()),
            spawn.definition,
        );
        let has_pet_owner =
            body.is_some_and(|b| b.components.contains("STUPetComponent")) || create_flags.has_pet;
        let pet_owner = has_pet_owner
            .then(|| {
                self.spatial()
                    .spatial_frame
                    .as_ref()
                    .and_then(|(_, frame)| frame.primary_possessor(owner))
            })
            .flatten();
        let receiver = self
            .deployable_graphs()
            .and_then(|(g, _)| receivers::ReceiverShape::from_definition(&g, spawn.definition));
        let slope_cutoff = if receiver.is_some() { 0.5 } else { 0.999 };
        let (effective_yaw, surface_pitch) =
            normal
                .filter(|n| n[1] < slope_cutoff)
                .map_or((yaw, None), |n| {
                    let (sy, sp) = crate::game_combat::mine_room::surface_angles(n);
                    (sy, Some(sp))
                });
        let ecs_entity = self.spawn_actor_subject(pet_owner);
        let component = if proximity.is_some() {
            // The room owns the authored tracking and radial damage.
            None
        } else if let Some((graphs, mode)) = graphs_and_mode.as_ref() {
            let spatial_frame = self
                .spatial()
                .spatial_frame
                .as_ref()
                .map(|(_, f)| Arc::clone(f));
            match self.start_entity_vm_ecs(
                ecs_entity,
                Arc::clone(graphs),
                *mode,
                entity,
                owner,
                team,
                spawn.definition,
                position,
                tick,
                spatial_frame,
                spawn.on_spawn_graph,
                false,
                vitals.as_ref(),
            ) {
                Ok(component) => component,
                Err(error) => {
                    self.world.despawn(ecs_entity);
                    self.record_diagnostic(format!("impact actor {entity} startup: {error}"));
                    return;
                }
            }
        } else {
            None
        };
        // Adopt script-created health pools (e.g. Orisa barrier 3032) before OP_CREATE
        // so Component 51 ships on the initial create record instead of a follow-up tick.
        if let Some(mut sv) = self
            .world
            .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(ecs_entity)
        {
            if sv.vitals.maximum() > 0.0 && vitals.is_none() {
                vitals = Some(sv.vitals.clone());
            } else if let Some(ref v) = vitals {
                sv.vitals = v.clone();
            }
        }
        let with_create_movement = create_flags.requires_create_movement();
        let Some(mut update) = entity_create_update_ext(
            entity,
            team,
            0, // A deployed projectile inherits team affiliation alone.
            spawn.definition,
            None,
            position,
            effective_yaw,
            None,
            vitals.as_ref(),
            supported,
            pet_owner,
            with_create_movement,
        ) else {
            self.world.despawn(ecs_entity);
            return;
        };
        if let Some(pitch) = surface_pitch {
            if let Some(Operation::Create(create)) = &mut update.operation {
                create.rotation = crate::game_body::surface_rotation(effective_yaw, pitch);
                if let Some(mv) = &mut create.movement {
                    mv.body_pitch = pitch;
                    mv.flags &= !crate::world::KEEP_MOVEMENT_ROTATION;
                }
            }
        }
        self.apply_body_presentation(owner, spawn.definition, &mut update);
        let armed_effects = graphs_and_mode.as_ref().and_then(|(graphs, _)| {
            crate::script_snapshot_wire::ArmingEffects::from_definition(graphs, body?)
        });
        // Only a successful create can displace an existing actor. A recast
        // already frees a slot, so it must not also evict an unrelated actor.
        // OpenWatch provenance: `internal/game/entities/entities.go` `keepPets`
        // (single-slot deployable replacement without hardcoded GUIDs or HP cutoffs).
        let replaces_barrier =
            receiver.is_some() && vitals.as_ref().is_some_and(|v| v.maximum() > 0.0);
        if controller.is_none()
            && replaces_barrier
            && self.iter_deployables().any(|(_, dep)| {
                dep.owner == owner
                    && dep.definition == spawn.definition
                    && dep.native_projectile_token.is_none()
                    && dep.spawned_tick == tick
                    && same_cast_position(dep.position, position)
            })
        {
            self.world.despawn(ecs_entity);
            return;
        }
        let mut stale = Vec::new();
        let mut oldest = None;
        let mut count = 0;
        for (wire, dep) in self.iter_deployables().filter(|(_, d)| d.owner == owner) {
            oldest.get_or_insert(wire);
            count += 1;
            if replaces_barrier
                && dep.definition == spawn.definition
                && dep.native_projectile_token.is_none()
            {
                stale.push(wire);
            }
        }
        if stale.is_empty() && count >= MAX_DEPLOYABLES_PER_OWNER {
            stale.extend(oldest);
        }
        for wire in stale {
            self.retire_deployable(wire);
        }
        if let Some(source) = controller {
            self.actors_index_mut()
                .landed_controllers
                .insert((source.wire, source.spawned_tick));
        }
        let fuse = self.projectile_fuse(spawn.definition);
        let max_ticks = if let Some(p) = &proximity {
            p.lifetime
        } else if component.is_some() {
            SCRIPTED_DEPLOYABLE_MAX_TICKS
        } else {
            SCRIPTLESS_DEPLOYABLE_TICKS
        };
        self.insert_deployable_entity(
            entity,
            RoomDeployable {
                owner,
                ecs_entity,
                team,
                definition: spawn.definition,
                position,
                yaw: effective_yaw,
                vitals,
                create_components: supported,
                pet_owner,
                with_create_movement,
                proximity,
                spawned_tick: tick,
                max_ticks,
                armed_effects,
                observer_baseline: None,
                receiver,
                native_projectile_token: None,
                projectile_controller_stopped: false,
                retain_while_remote_active: false,
                projectile_velocity: [0.0; 3],
                pull: None,
                fuse,
                script_motion: motion::ScriptMotion::default(),
                component,
                retirement_requested: false,
            },
        );
        self.events_mut().created.push(update);
    }

    /// Spawn the scripted entity of a player field (for example, a Biotic Field)
    /// on the single `RoomScriptWorld`. The published create is the one every
    /// observer can resolve, placed in the world. The shooter's connection turns
    /// it into a child of its own confirmed canister in `WorldDelivery::create_bot`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_field_deployable(
        &mut self,
        owner: u32,
        team: u8,
        definition: u64,
        skin_guid: u64,
        position: Vec3,
        tick: u32,
    ) -> Option<u32> {
        let (graphs, mode) = self.deployable_graphs()?;
        let entity = next_deployable_wire_id();
        let create_flags = resolve_entity_create_components(Some(&graphs), definition);
        // A field holds no health, so only its team filter and its pet master
        // are mirrored. The client colours the field from the team.
        let create_components = resolve_entity_mirror_components(Some(&graphs), definition, false);
        let pet_owner = create_flags
            .has_pet
            .then(|| {
                let player = self.actors_index().players_by_wire.get(&owner)?;
                let state = self.world.get::<super::PlayerBodyState>(*player)?;
                Some(state.owner)
            })
            .flatten();
        let mut update = entity_create_update_ext(
            entity,
            team,
            0,
            definition,
            None,
            position,
            0,
            None,
            None,
            create_components,
            pet_owner,
            true,
        )?;
        if let Some(Operation::Create(create)) = &mut update.operation {
            if skin_guid != 0 && create_flags.has_skin_override {
                create.skin.guid = skin_guid;
            }
        }
        let ecs_entity = self.world.spawn_empty().id();
        let spatial_frame = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, f)| Arc::clone(f));
        let component = self
            .start_entity_vm_ecs(
                ecs_entity,
                Arc::clone(&graphs),
                mode,
                entity,
                owner,
                team,
                definition,
                position,
                tick,
                spatial_frame,
                None,
                false,
                None,
            )
            .unwrap_or_else(|error| {
                self.record_diagnostic(format!("field actor {entity} startup: {error}"));
                None
            });
        self.insert_deployable_entity(
            entity,
            RoomDeployable {
                owner,
                ecs_entity,
                team,
                definition,
                position,
                yaw: 0,
                vitals: None,
                create_components,
                pet_owner,
                with_create_movement: true,
                proximity: None,
                spawned_tick: tick,
                max_ticks: SCRIPTED_DEPLOYABLE_MAX_TICKS,
                armed_effects: None,
                observer_baseline: None,
                receiver: None,
                native_projectile_token: None,
                projectile_controller_stopped: false,
                retain_while_remote_active: false,
                projectile_velocity: [0.0; 3],
                pull: None,
                fuse: None,
                script_motion: motion::ScriptMotion::default(),
                component,
                retirement_requested: false,
            },
        );
        self.events_mut().created.push(update);
        Some(entity)
    }

    /// Teleporter interact (`F`): when an allied player presses Interact within 2.5m
    /// of one pad of a paired allied deployable/pet (e.g. Symmetra Teleporter),
    /// return the paired exit pad position.
    pub(in crate::game_combat) fn teleporter_exit_for(
        &self,
        position: Vec3,
        team: u8,
    ) -> Option<(Vec3, u32)> {
        let graphs = self.deployable_graphs().map(|(graphs, _)| graphs);
        let pads: Vec<(u32, u64, Vec3, u32)> = self
            .iter_pets()
            .filter(|(_, p)| {
                p.team == team
                    && !p.retirement_requested
                    && p.can_pair(graphs.as_deref())
                    && p.vitals.as_ref().is_none_or(|v| v.death().is_none())
            })
            .map(|(w, p)| (w, p.definition, p.position, p.owner))
            .chain(
                self.iter_deployables()
                    .filter(|(_, d)| {
                        d.team == team
                            && d.proximity.is_none()
                            && d.receiver.is_none()
                            && d.fuse.is_none()
                            && d.pull.is_none()
                            && d.native_projectile_token.is_none()
                            && !graphs
                                .as_deref()
                                .is_some_and(|g| sentry::is_sentry(g, d.definition))
                            && !d.retirement_requested
                            && d.vitals.as_ref().is_none_or(|v| v.death().is_none())
                    })
                    .map(|(w, d)| (w, d.definition, d.position, d.owner)),
            )
            .collect();
        let mut nearest = None;
        for &(wire, def, pos, owner) in &pads {
            let dist = (pos[0] - position[0])
                .hypot(pos[2] - position[2])
                .hypot(pos[1] - position[1]);
            if dist <= 2.5 && nearest.is_none_or(|(best, _)| dist < best) {
                if let Some(&(_, _, dest, _)) =
                    pads.iter().find(|&&(other_w, other_def, _, other_owner)| {
                        other_w != wire
                            && other_owner == owner
                            && RoomPet::paired_definitions(graphs.as_deref(), def, other_def)
                    })
                {
                    nearest = Some((dist, ([dest[0], dest[1] + 0.1, dest[2]], owner)));
                }
            }
        }
        nearest.map(|(_, exit)| exit)
    }
}
