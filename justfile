set dotenv-load := true

[private]
default:
    #!/bin/sh
    cat <<'HELP'
    Vertices SDK

    Getting started
        just demo batch    Sign and verify a reading
        just live          Start the local telemetry dashboard
        just docs          Serve the documentation

    Development
        just shell         Enter the Nix development environment
        just check         Run the main repository checks
        just --list        Explore commands
        just --list test   List individual tests
    HELP

# Enter the reproducible development environment.
shell:
    nix develop

# Run the main repository checks, including local contract integration.
check: test::rust test::core test::recovery test::live test::crypto test::batch test::portable \
    (bench "host") (bench "posix") (bench "embassy") contract::test test::anchor contract::integration

# Benchmark host, posix, embassy, zephyr, rv32, rv32-compare or m33.
[arg('target', pattern='host|posix|embassy|zephyr|rv32|rv32-compare|m33')]
bench target:
    if [ {{quote(target)}} = host ]; then python3 -B tests/bench_capture.py; fi
    scripts/bench-embedded.sh {{quote(target)}}

# Run individual SDK checks.
mod test 'just/test.just'

# Try the offline batch demo.
mod demo 'just/demo.just'

# Start local telemetry or connect a Zenoh viewer.
mod live 'just/live.just'

# Build, flash and monitor devices.
mod board 'just/board.just'

# Test the registry locally or explicitly target Base Sepolia.
mod contract 'just/contract.just'

# Serve, build or check the documentation.
mod docs 'just/docs.just'
