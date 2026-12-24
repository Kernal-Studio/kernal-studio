//! Control ports of a project, `.c64/joystick.toml` (decision 0016): what is
//! plugged into each port, what drives it, its autofire and second button.
//! The keys, the gamepad controls and the autofire rate stay in `c64.toml`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::joystick::{Device, Input, JoystickSettings};
use crate::project_dir;

/// Same names as in the `[joystick]` section of `c64.toml`. What is missing
/// or unknown is taken from there.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Ports {
    port1_device: Option<String>,
    port1_input: Option<String>,
    port1_autofire: Option<bool>,
    port1_second_button: Option<bool>,
    port2_device: Option<String>,
    port2_input: Option<String>,
    port2_autofire: Option<bool>,
    port2_second_button: Option<bool>,
}

/// `settings`, with the ports of the project at `root` if it has its own.
pub fn load(root: &Path, mut settings: JoystickSettings) -> Result<JoystickSettings, String> {
    let Some(ports) = project_dir::read::<Ports>(root, project_dir::JOYSTICK)? else {
        return Ok(settings);
    };
    let devices = [ports.port1_device, ports.port2_device];
    let inputs = [ports.port1_input, ports.port2_input];
    let autofire = [ports.port1_autofire, ports.port2_autofire];
    let second = [ports.port1_second_button, ports.port2_second_button];
    for i in 0..2 {
        if let Some(d) = devices[i].as_deref().and_then(Device::from_key) {
            settings.devices[i] = d;
        }
        if let Some(input) = inputs[i].as_deref().and_then(Input::from_key) {
            settings.inputs[i] = input;
        }
        settings.autofire[i] = autofire[i].unwrap_or(settings.autofire[i]);
        settings.second_button[i] = second[i].unwrap_or(settings.second_button[i]);
    }
    settings.check_ports();
    Ok(settings)
}

/// Writes the ports of the project, all of them: they no longer follow
/// `c64.toml`.
pub fn save(root: &Path, settings: &JoystickSettings) -> Result<(), String> {
    let device = |i: usize| Some(settings.devices[i].key().to_owned());
    let input = |i: usize| Some(settings.inputs[i].key().to_owned());
    let ports = Ports {
        port1_device: device(0),
        port1_input: input(0),
        port1_autofire: Some(settings.autofire[0]),
        port1_second_button: Some(settings.second_button[0]),
        port2_device: device(1),
        port2_input: input(1),
        port2_autofire: Some(settings.autofire[1]),
        port2_second_button: Some(settings.second_button[1]),
    };
    project_dir::write(root, project_dir::JOYSTICK, &ports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;

    #[test]
    fn ports_of_a_project() {
        let tmp = TempDir::new();
        let root = &tmp.0;
        let mut global = JoystickSettings::default();
        global.keys[4] = egui::Key::Space;
        global.autofire = [true; 2];
        // Without a file: those of c64.toml, and nothing is created.
        assert_eq!(load(root, global.clone()), Ok(global.clone()));
        assert!(!root.join(project_dir::DIR).exists());

        let mut project = global.clone();
        project.devices = [Device::Paddles, Device::None];
        project.set_input(0, Input::Keys);
        project.autofire = [false, true];
        project.second_button = [true, false];
        save(root, &project).unwrap();
        // The keys are not those of the project.
        let text = std::fs::read_to_string(project_dir::file(root, project_dir::JOYSTICK)).unwrap();
        assert!(!text.contains("Space"));
        assert_eq!(load(root, global), Ok(project.clone()));
        let other_keys = JoystickSettings::default();
        assert_eq!(
            load(root, other_keys.clone()).unwrap().keys,
            other_keys.keys
        );
    }

    #[test]
    fn partial_or_wrong_file() {
        let tmp = TempDir::new();
        let root = &tmp.0;
        let path = project_dir::file(root, project_dir::JOYSTICK);
        std::fs::create_dir(root.join(project_dir::DIR)).unwrap();
        // A light pen only fits port 1; an unknown input is left out.
        std::fs::write(
            &path,
            "# mine\nport1_device = \"mouse\"\nport2_device = \"lightpen\"\nport2_input = \"x\"\n",
        )
        .unwrap();
        let d = JoystickSettings::default();
        let s = load(root, d.clone()).unwrap();
        assert_eq!(s.devices, [Device::Mouse, Device::Joystick]);
        assert_eq!(s.inputs, d.inputs);
        save(root, &s).unwrap();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .starts_with("# mine")
        );
        std::fs::write(&path, "port1_autofire = 3\n").unwrap();
        assert!(load(root, d).is_err());
    }
}
