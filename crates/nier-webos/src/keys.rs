use crate::sdl;
pub use nier_platform::input::{OkHoldTracker, RemoteKey};

pub fn map_sdl_key(ev: &sdl::SDL_KeyboardEvent) -> Option<RemoteKey> {
    match ev.keysym.scancode {
        sdl::SDL_WEBOS_SCANCODE_BACK => return Some(RemoteKey::Back),
        sdl::SDL_WEBOS_SCANCODE_RED => return Some(RemoteKey::Red),
        sdl::SDL_WEBOS_SCANCODE_GREEN => return Some(RemoteKey::Green),
        sdl::SDL_WEBOS_SCANCODE_YELLOW => return Some(RemoteKey::Yellow),
        sdl::SDL_WEBOS_SCANCODE_BLUE => return Some(RemoteKey::Blue),
        sdl::SDL_WEBOS_SCANCODE_CH_UP => return Some(RemoteKey::ChannelUp),
        sdl::SDL_WEBOS_SCANCODE_CH_DOWN => return Some(RemoteKey::ChannelDown),
        sdl::SDL_WEBOS_SCANCODE_EXIT => return Some(RemoteKey::Exit),
        sdl::SDL_SCANCODE_AUDIOPLAY => return Some(RemoteKey::Play),
        sdl::SDL_SCANCODE_PAUSE => return Some(RemoteKey::Pause),
        sdl::SDL_SCANCODE_AUDIOSTOP | sdl::SDL_SCANCODE_STOP => return Some(RemoteKey::Stop),
        sdl::SDL_SCANCODE_AUDIOREWIND => return Some(RemoteKey::Rewind),
        sdl::SDL_SCANCODE_AUDIOFASTFORWARD => return Some(RemoteKey::FastForward),
        sdl::SDL_SCANCODE_UP => return Some(RemoteKey::Up),
        sdl::SDL_SCANCODE_DOWN => return Some(RemoteKey::Down),
        sdl::SDL_SCANCODE_LEFT => return Some(RemoteKey::Left),
        sdl::SDL_SCANCODE_RIGHT => return Some(RemoteKey::Right),
        sdl::SDL_SCANCODE_RETURN | sdl::SDL_SCANCODE_KP_ENTER | sdl::SDL_SCANCODE_SELECT => {
            return Some(RemoteKey::Ok)
        }
        sdl::SDL_SCANCODE_BACKSPACE | sdl::SDL_SCANCODE_ESCAPE | sdl::SDL_SCANCODE_AC_BACK => {
            return Some(RemoteKey::Back)
        }
        _ => {}
    }

    match ev.keysym.sym {
        sdl::SDLK_LEFT => Some(RemoteKey::Left),
        sdl::SDLK_RIGHT => Some(RemoteKey::Right),
        sdl::SDLK_UP => Some(RemoteKey::Up),
        sdl::SDLK_DOWN => Some(RemoteKey::Down),
        sdl::SDLK_RETURN | sdl::SDLK_KP_ENTER | sdl::SDLK_SELECT => Some(RemoteKey::Ok),
        sdl::SDLK_AC_BACK | sdl::SDLK_ESCAPE | sdl::SDLK_BACKSPACE => Some(RemoteKey::Back),
        sdl::SDLK_AUDIOPLAY | 415 => Some(RemoteKey::Play),
        sdl::SDLK_PAUSE | 19 => Some(RemoteKey::Pause),
        sdl::SDLK_AUDIOSTOP | 413 => Some(RemoteKey::Stop),
        sdl::SDLK_AUDIOREWIND | 412 => Some(RemoteKey::Rewind),
        sdl::SDLK_AUDIOFASTFORWARD | 417 => Some(RemoteKey::FastForward),
        _ => None,
    }
}
