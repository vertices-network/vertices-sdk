set working-directory := '..'

[private]
@default:
    {{quote(just_executable())}} --list board

# Build, flash and monitor the ESP32-C6-Pico.
mod c6 'c6.just'
