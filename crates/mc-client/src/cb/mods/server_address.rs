//! `ModuleServerAddress`: the address of the server the player is on, with
//! its icon.

use super::simple::{self, Icon, Java, Kind, Size, View};
use crate::cb::hud::Hud;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;

pub const HIDE_IN_SINGLEPLAYER: &str = "Hide in Singleplayer";

/// `ServerListEntryNormal.func_148297_b`'s check of a stored icon: a
/// base64 PNG exactly 64 pixels square, as RGBA.
pub fn decode_icon(base64: &str) -> Option<image::RgbaImage> {
    let bytes = crate::gui::widgets::base64_decode(base64)?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    (img.width() == 64 && img.height() == 64).then_some(img)
}

/// The Server Address mod's state: the icon texture it made.
#[derive(Default)]
pub struct ServerAddress {
    /// The location and the stored icon the `servers/<ip>/icon` texture
    /// was last made for.
    made: Option<(String, Option<String>)>,
}

impl ServerAddress {
    /// `getValueString`: the server's address, "Singleplayer" unless hidden
    /// there.
    fn address(s: &Settings, v: &View<'_>) -> Option<String> {
        match &v.info.server {
            Some(ip) => Some(ip.clone()),
            None => (!s.bool(HIDE_IN_SINGLEPLAYER)).then(|| "Singleplayer".to_string()),
        }
    }
}

impl Kind for ServerAddress {
    fn extra_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(HIDE_IN_SINGLEPLAYER, false)
                .desc("Hides the mod in Singleplayer.")
                .level(Level::Medium),
        );
    }

    fn size(&self) -> Size {
        Size::new(10.0, 16.0, 64.0, 40.0, 56.0, 80.0)
    }

    fn default_format(&self) -> &'static str {
        "%VALUE%"
    }

    /// The texture the server list makes of a server's stored icon
    /// (`servers/<ip>/icon`), for the icon. A server without a valid icon
    /// has none, and binding it shows the missing texture.
    fn prepare(&mut self, _s: &Settings, hud: &mut Hud<'_, '_, '_>) {
        let Some(ip) = hud.info.server.as_deref() else {
            return;
        };
        let location = format!("servers/{ip}/icon");
        let data = hud.info.server_icon.as_deref();
        if self
            .made
            .as_ref()
            .is_some_and(|(l, d)| *l == location && d.as_deref() == data)
        {
            return;
        }
        self.made = Some((location.clone(), data.map(str::to_string)));
        if let Some(img) = data.and_then(decode_icon) {
            let ctx = &mut *hud.ctx;
            ctx.textures
                .set_dynamic(&mut ctx.gpu, &location, 64, 64, img.as_raw());
        }
    }

    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        Ok(ServerAddress::address(s, v))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("IP".into())
    }

    /// `getPreviewString`: shown in single player only (where the value
    /// can be hidden).
    fn preview_string(&mut self, _s: &Settings, v: &View<'_>) -> String {
        v.info
            .server
            .clone()
            .unwrap_or_else(|| "minehq.com".to_string())
    }

    fn icon(&mut self, s: &Settings, v: &View<'_>) -> Option<Icon> {
        Some(match &v.info.server {
            Some(ip) => Icon::Dynamic(format!("servers/{ip}/icon")),
            None if !s.bool(HIDE_IN_SINGLEPLAYER) => {
                Icon::Resource("minecraft/textures/misc/unknown_server.png".into())
            }
            None => Icon::Resource(format!(
                "minecraft/client/icons/servers/{}.png",
                self.preview_string(s, v)
            )),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleServerAddress()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(
        super::SERVER_ADDRESS,
        "[minehq.com]",
        ServerAddress::default(),
    );
    m.description = "Displays the address of the current connected server.";
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(names(&m), base_names(&[HIDE_IN_SINGLEPLAYER], &[], &[]));
        let s = &m.settings;
        assert_eq!(s.get(HIDE_IN_SINGLEPLAYER).value, Value::Bool(false));
        assert_eq!(s.get(HIDE_IN_SINGLEPLAYER).level, Some(Level::Medium));
        assert_eq!(s.get(simple::BACKGROUND_HEIGHT).value, Value::Float(16.0));
        assert_eq!(
            (
                s.get(simple::BACKGROUND_HEIGHT).min_f(),
                s.get(simple::BACKGROUND_HEIGHT).max_f()
            ),
            (Some(10.0), Some(64.0))
        );
        assert_eq!(s.str(simple::FORMAT_BACKGROUND), "%VALUE%");
        assert_eq!(s.str(simple::FORMAT_NO_BACKGROUND), "[%VALUE%]");
        assert_eq!(
            m.description,
            "Displays the address of the current connected server."
        );
    }

    #[test]
    fn value_preview_and_icon() {
        let mut m = module();
        let mut k = ServerAddress::default();
        let single = HudInfo::default();
        let v = view(&single);
        assert_eq!(k.value(&m.settings, &v), Ok(Some("Singleplayer".into())));
        assert_eq!(
            k.icon(&m.settings, &v),
            Some(Icon::Resource(
                "minecraft/textures/misc/unknown_server.png".into()
            ))
        );
        m.settings.get_mut(HIDE_IN_SINGLEPLAYER).value = true.into();
        assert_eq!(k.value(&m.settings, &v), Ok(None));
        assert_eq!(k.preview_string(&m.settings, &v), "minehq.com");
        assert_eq!(
            k.icon(&m.settings, &v),
            Some(Icon::Resource(
                "minecraft/client/icons/servers/minehq.com.png".into()
            ))
        );
        let remote = HudInfo {
            server: Some("mc.example.net:25570".into()),
            ..Default::default()
        };
        let v = view(&remote);
        assert_eq!(
            k.value(&m.settings, &v),
            Ok(Some("mc.example.net:25570".into()))
        );
        assert_eq!(
            k.icon(&m.settings, &v),
            Some(Icon::Dynamic("servers/mc.example.net:25570/icon".into()))
        );
        assert_eq!(k.label(&m.settings, &v), Ok("IP".into()));
    }

    #[test]
    fn icons_must_be_64_pixel_pngs() {
        fn png(w: u32, h: u32) -> String {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(w, h)
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut s = String::new();
            for c in out.into_inner().chunks(3) {
                let n = c
                    .iter()
                    .enumerate()
                    .fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
                for i in 0..4 {
                    if i <= c.len() {
                        s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
                    } else {
                        s.push('=');
                    }
                }
            }
            s
        }
        assert!(decode_icon(&png(64, 64)).is_some());
        assert!(decode_icon(&png(32, 32)).is_none());
        assert!(decode_icon(&png(64, 63)).is_none());
        assert!(decode_icon("not base64 *").is_none());
    }
}
