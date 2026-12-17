set working-directory := '..'

[private]
@default:
    {{quote(just_executable())}} --list contract

# Use the compiler supplied by the development shell, without network lookups.
test:
    base-forge test --root contracts --offline --use "$(command -v solc)"

# Exercise the registry locally. Use --verbose for details. base-sepolia spends test ETH.
[arg('network', pattern='anvil|base-sepolia')]
[arg('verbose', long, value='1')]
integration network='anvil' verbose=env('INTEGRATION_VERBOSE', '0'):
    INTEGRATION_VERBOSE={{quote(verbose)}} scripts/smoke-test-base-anvil.sh --{{network}}

# Deploy to Base Sepolia with BASE_SEPOLIA_RPC_URL and DEPLOYER_PRIVATE_KEY.
[arg('network', pattern='base-sepolia')]
deploy network:
    scripts/deploy-base-sepolia.sh
