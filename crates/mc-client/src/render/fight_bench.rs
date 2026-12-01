//! A development aid, not part of the game: the CPU time of drawing a
//! fight's players and sparks into a `Tess`, on a real (software) wgpu
//! device. `cargo test -p mc-client --release fight_bench -- --ignored
//! --nocapture` prints microseconds a frame.

use super::*;
use crate::entity::other_player::OtherPlayer;
use crate::entity::particle::{CritTarget, FxSettings, SpawnCtx};
use crate::entity::player::PlayerEntity;
use crate::game::Game;
use crate::player::PlayerState;
use crate::world_view::ClientWorld;
use mc_core::JavaRandom;
use mc_item::{ItemStack, item_by_name};
use std::time::Instant;

fn enchanted(name: &str) -> ItemStack {
    let mut s = ItemStack::new(item_by_name(name).unwrap(), 1, 0);
    let mut e = mc_nbt::NbtCompound::new();
    e.put_short("id", if name.ends_with("sword") { 16 } else { 0 });
    e.put_short("lvl", 2);
    let mut list = mc_nbt::NbtList::new();
    list.push_compound(e).unwrap();
    let mut tag = mc_nbt::NbtCompound::new();
    tag.put_list("ench", list);
    s.tag = Some(tag);
    s
}

fn fighter(id: i32, name: &str, x: f64, hurt: i32) -> OtherPlayer {
    let mut p = OtherPlayer::new(id, name.to_string());
    p.e.set_position(x, 70.0, 3.0);
    p.e.prev_pos_x = x;
    p.e.prev_pos_y = 70.0;
    p.e.prev_pos_z = 3.0;
    p.state.inventory.armor = [
        Some(enchanted("diamond_boots")),
        Some(enchanted("diamond_leggings")),
        Some(enchanted("diamond_chestplate")),
        Some(enchanted("diamond_helmet")),
    ];
    p.state.inventory.main[0] = Some(enchanted("diamond_sword"));
    p.hurt_time = hurt;
    p.max_hurt_time = 10;
    p.limb_swing_amount = 0.8;
    p.prev_limb_swing_amount = 0.8;
    p.limb_swing = 3.0;
    p
}

#[test]
#[ignore = "a benchmark: needs a wgpu adapter (lavapipe will do)"]
fn fight_bench() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
    let Some(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("no adapter");
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
    let mut gui = mc_render::GuiRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    let dir = std::env::temp_dir().join("mcrs-fight-bench");
    std::fs::create_dir_all(dir.join("minecraft")).unwrap();
    let assets = Assets::new(&dir).unwrap();
    let mut textures = Textures::default();
    let atlas = TextureAtlas::empty_placeholder();
    let font =
        mc_render::VanillaFont::new(&vec![255; 128 * 128 * 4], 128, 128, &[0x0f; 65536], false);

    let mut game = Game::new(
        ClientWorld::new(),
        PlayerState::new(crate::player::GameType::Survival),
        PlayerEntity::new(),
        0,
        0,
    );
    game.entity.e.set_position(0.0, 70.0, 0.0);
    let players: i32 = std::env::var("MCRS_FIGHT_PLAYERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2);
    for i in 0..players {
        game.players
            .push(fighter(10 + i, &format!("Bot{i}"), i as f64 * 1.5, 5));
    }
    // A few crits' worth of sparks, as a combo leaves them.
    let mut rand = JavaRandom::new(1);
    let world = ClientWorld::new();
    for i in 0..if players > 0 { 6 } else { 0 } {
        let mut ctx = SpawnCtx {
            world: &world,
            camera: [0.0, 71.6, 0.0],
            setting: 0,
            fx: FxSettings::default(),
            rand: &mut rand,
            players: &[],
        };
        let target = CritTarget {
            pos_x: 0.0,
            pos_z: 3.0,
            min_y: 70.0,
            width: 0.6,
            height: 1.8,
        };
        game.effects.add_crit_emitter(
            &mut ctx,
            i,
            target,
            if i % 2 == 0 { "crit" } else { "magicCrit" },
            1.0,
        );
    }
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut tr = mc_render::TessRenderer::new(&device, format, &gui);
    let target = |format, usage| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 1920,
                    height: 1080,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let color = target(format, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let depth = target(
        wgpu::TextureFormat::Depth32Float,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let nametag = crate::cb::mods::nametag::NametagStyle::default();
    let scene_us = std::cell::Cell::new(0.0);
    let stages = std::cell::Cell::new([0.0f64; 4]);
    let pause = std::cell::Cell::new(0.0);
    let frame = |gui: &mut mc_render::GuiRenderer,
                 textures: &mut Textures,
                 tr: &mut mc_render::TessRenderer,
                 record: bool| {
        let started = Instant::now();
        let mut rc = RenderCtx {
            gpu: Gpu {
                device: &device,
                queue: &queue,
                gui,
            },
            assets: &assets,
            textures,
            atlas: &atlas,
            atlas_texture: TextureId::WHITE,
            grass: 0,
            foliage: 0,
            sun_brightness: 1.0,
            gamma: 0.0,
            sky_flash: false,
            night_vision: 0.0,
            now_ms: 0,
            font: Some(&font),
            show_capes: true,
            glint: Default::default(),
            hit_color: Default::default(),
            cosmetics: Default::default(),
            others: Default::default(),
        };
        let mut t = Tess::new(1920, 1080);
        for p in &game.players {
            let rel = Vec3::new(p.e.pos_x as f32, 70.0 - 71.62, 3.0);
            player::render_other_player(
                &mut t,
                &mut rc,
                &game,
                p,
                rel,
                0.5,
                (0.0, 0.0),
                true,
                false,
                &nametag,
            );
        }
        overlays::render_particles(
            &mut t,
            &mut rc,
            &game,
            DVec3::new(0.0, 71.62, 0.0),
            0.5,
            false,
        );
        scene_us.set(scene_us.get() + started.elapsed().as_secs_f64() * 1e6);
        if !record {
            return t.commands.len();
        }
        let t0 = Instant::now();
        tr.start_frame();
        let draw = tr.prepare(&device, &t);
        let t1 = Instant::now();
        tr.upload(&device, &queue);
        let t2 = Instant::now();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color,
                    resolve_target: None,
                    ops: wgpu::Operations::default(),
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations::default()),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let Some(d) = draw {
                tr.record(&mut pass, &t, d, gui);
            }
        }
        let t3 = Instant::now();
        queue.submit([encoder.finish()]);
        let t4 = Instant::now();
        let paused = Instant::now();
        let _ = device.poll(wgpu::Maintain::Wait);
        pause.set(pause.get() + paused.elapsed().as_secs_f64() * 1e6);
        let mut st = stages.get();
        for (i, d) in [t1 - t0, t2 - t1, t3 - t2, t4 - t3].into_iter().enumerate() {
            st[i] += d.as_secs_f64() * 1e6;
        }
        stages.set(st);
        t.commands.len()
    };
    let n: u32 = std::env::var("MCRS_FIGHT_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20_000);
    let record = std::env::var("MCRS_FIGHT_RECORD").is_ok_and(|v| !v.is_empty());
    for _ in 0..n / 10 {
        frame(&mut gui, &mut textures, &mut tr, record);
    }
    // The command buffers recorded so far are dropped unsubmitted; let
    // wgpu reclaim them.
    let _ = device.poll(wgpu::Maintain::Wait);
    scene_us.set(0.0);
    stages.set([0.0; 4]);
    pause.set(0.0);
    let start = Instant::now();
    let mut cmds = 0;
    for i in 0..n {
        cmds = frame(&mut gui, &mut textures, &mut tr, record);
        if i % 256 == 0 {
            let _ = device.poll(wgpu::Maintain::Poll);
        }
    }
    let us = (start.elapsed().as_secs_f64() * 1e6 - pause.get()) / n as f64;
    println!(
        "fight_bench: {:.2} us a frame, {:.2} us of it the scene ({} players, {} sparks, {} draws)",
        us,
        scene_us.get() / n as f64,
        game.players.len(),
        game.effects.misc.len(),
        cmds
    );
    let st = stages.get().map(|v| v / n as f64);
    println!(
        "fight_bench: prepare {:.2}, upload {:.2}, pass {:.2}, finish+submit {:.2} us",
        st[0], st[1], st[2], st[3]
    );
}
