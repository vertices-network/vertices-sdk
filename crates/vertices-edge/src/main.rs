use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};

const DEFAULT_REGISTRY: &str = "0x13a92F34D61Ae4e73193FC62C14e0756e02332F0";
const BASE_SEPOLIA_CHAIN_ID: &str = "84532";

struct ProvisioningRequest {
    device_id: String,
    ed25519_public_key: String,
    evm_address: String,
    registry: String,
}

fn usage() -> ! {
    eprintln!(
        "Usage:\n  edge provision (--device-url https://… --token <token> --ca-cert <manufacturer-ca.pem> | \n             --device-id 0x… --ed25519-public-key 0x… --evm-address 0x…) [--registry 0x…]\n\n\
         The HTTPS form fetches public keys after verifying the device certificate against the manufacturer CA.\n\
         Requires BASE_SEPOLIA_RPC_URL and DEPLOYER_PRIVATE_KEY."
    );
    std::process::exit(2);
}

fn hexadecimal(value: &str, bytes: usize, name: &str) -> Result<(), String> {
    if value.len() != 2 + bytes * 2
        || !value.starts_with("0x")
        || !value[2..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(format!(
            "{name} must be a 0x-prefixed {bytes}-byte hexadecimal value"
        ));
    }
    Ok(())
}

fn option_value(
    arguments: &mut impl Iterator<Item = String>,
    flag: &str,
) -> Result<String, String> {
    arguments
        .next()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn json_string(document: &str, field: &str) -> Result<String, String> {
    let prefix = format!("\"{field}\":\"");
    let start = document
        .find(&prefix)
        .ok_or_else(|| format!("device response has no {field}"))?
        + prefix.len();
    let end = document[start..]
        .find('\"')
        .ok_or_else(|| format!("device response has invalid {field}"))?
        + start;
    Ok(document[start..end].to_owned())
}

fn fetch_identity(
    device_url: &str,
    token: &str,
    ca_cert: &str,
) -> Result<ProvisioningRequest, String> {
    if !device_url.starts_with("https://") {
        return Err("--device-url must use https://".to_owned());
    }
    if token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("--token must be a 32-byte hexadecimal value".to_owned());
    }
    let endpoint = format!("{}/v1/identity", device_url.trim_end_matches('/'));
    let mut child = Command::new("curl")
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not execute curl: {error}"))?;
    let config = format!(
        "fail\nsilent\nshow-error\ncacert = \"{ca_cert}\"\nheader = \"Authorization: Bearer {token}\"\nurl = \"{endpoint}\"\n"
    );
    child
        .stdin
        .take()
        .ok_or_else(|| "could not open curl configuration input".to_owned())?
        .write_all(config.as_bytes())
        .map_err(|error| format!("could not configure curl: {error}"))?;
    let output = child
        .wait_with_output()
        .map_err(|error| format!("could not wait for curl: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "device identity request failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let document = String::from_utf8(output.stdout)
        .map_err(|_| "device returned non-UTF-8 identity data".to_owned())?;
    let request = ProvisioningRequest {
        device_id: json_string(&document, "device_id")?,
        ed25519_public_key: json_string(&document, "ed25519_public_key")?,
        evm_address: json_string(&document, "evm_address")?,
        registry: DEFAULT_REGISTRY.to_owned(),
    };
    hexadecimal(&request.device_id, 16, "device ID")?;
    hexadecimal(&request.ed25519_public_key, 32, "Ed25519 public key")?;
    hexadecimal(&request.evm_address, 20, "EVM address")?;
    Ok(request)
}

fn parse_request() -> Result<ProvisioningRequest, String> {
    let mut arguments = env::args().skip(1);
    if arguments.next().as_deref() != Some("provision") {
        usage();
    }
    let mut device_id = None;
    let mut ed25519_public_key = None;
    let mut evm_address = None;
    let mut registry = None;
    let mut device_url = None;
    let mut token = None;
    let mut ca_cert = None;
    while let Some(flag) = arguments.next() {
        match flag.as_str() {
            "--device-id" => device_id = Some(option_value(&mut arguments, &flag)?),
            "--ed25519-public-key" => {
                ed25519_public_key = Some(option_value(&mut arguments, &flag)?)
            }
            "--evm-address" => evm_address = Some(option_value(&mut arguments, &flag)?),
            "--device-url" => device_url = Some(option_value(&mut arguments, &flag)?),
            "--token" => token = Some(option_value(&mut arguments, &flag)?),
            "--ca-cert" => ca_cert = Some(option_value(&mut arguments, &flag)?),
            "--registry" => registry = Some(option_value(&mut arguments, &flag)?),
            _ => return Err(format!("unknown option: {flag}")),
        }
    }
    if let Some(url) = device_url {
        if device_id.is_some() || ed25519_public_key.is_some() || evm_address.is_some() {
            return Err(
                "--device-url cannot be combined with explicit device public keys".to_owned(),
            );
        }
        let token = token
            .or_else(|| env::var("EDGE_PROVISIONING_TOKEN").ok())
            .ok_or_else(|| {
                "--token or EDGE_PROVISIONING_TOKEN is required with --device-url".to_owned()
            })?;
        let ca_cert =
            ca_cert.ok_or_else(|| "--ca-cert is required with --device-url".to_owned())?;
        let mut request = fetch_identity(&url, &token, &ca_cert)?;
        request.registry = registry.unwrap_or_else(|| DEFAULT_REGISTRY.to_owned());
        return Ok(request);
    }
    if token.is_some() || ca_cert.is_some() {
        return Err("--token and --ca-cert require --device-url".to_owned());
    }
    let request = ProvisioningRequest {
        device_id: device_id.ok_or_else(|| "--device-id is required".to_owned())?,
        ed25519_public_key: ed25519_public_key
            .ok_or_else(|| "--ed25519-public-key is required".to_owned())?,
        evm_address: evm_address.ok_or_else(|| "--evm-address is required".to_owned())?,
        registry: registry.unwrap_or_else(|| DEFAULT_REGISTRY.to_owned()),
    };
    hexadecimal(&request.device_id, 16, "device ID")?;
    hexadecimal(&request.ed25519_public_key, 32, "Ed25519 public key")?;
    hexadecimal(&request.evm_address, 20, "EVM address")?;
    hexadecimal(&request.registry, 20, "registry address")?;
    Ok(request)
}

fn environment(name: &str) -> Result<String, String> {
    env::var(name).map_err(|_| format!("{name} must be set"))
}

fn base_cast(arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("base-cast")
        .args(arguments)
        .output()
        .map_err(|error| format!("could not execute base-cast: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn provision(request: ProvisioningRequest) -> Result<(), String> {
    let rpc_url = environment("BASE_SEPOLIA_RPC_URL")?;
    let private_key = environment("DEPLOYER_PRIVATE_KEY")?;
    let chain_id = base_cast(&["chain-id", "--rpc-url", &rpc_url])?;
    if chain_id != BASE_SEPOLIA_CHAIN_ID {
        return Err(format!(
            "RPC chain ID is {chain_id}; expected Base Sepolia ({BASE_SEPOLIA_CHAIN_ID})"
        ));
    }
    let owner = base_cast(&["wallet", "address", "--private-key", &private_key])?;
    let contract_owner = base_cast(&[
        "call",
        &request.registry,
        "owner()(address)",
        "--rpc-url",
        &rpc_url,
    ])?;
    if !contract_owner.eq_ignore_ascii_case(&owner) {
        return Err(format!(
            "wallet {owner} is not the registry owner ({contract_owner})"
        ));
    }
    println!(
        "registering device {} to {}",
        request.device_id, request.registry
    );
    let receipt = base_cast(&[
        "send",
        &request.registry,
        "registerDevice(bytes16,bytes32,address)",
        &request.device_id,
        &request.ed25519_public_key,
        &request.evm_address,
        "--rpc-url",
        &rpc_url,
        "--private-key",
        &private_key,
        "--json",
    ])?;
    println!("{receipt}");
    Ok(())
}

fn main() {
    match parse_request().and_then(provision) {
        Ok(()) => {}
        Err(error) => {
            eprintln!("edge: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{hexadecimal, json_string};

    #[test]
    fn validates_hexadecimal_sizes() {
        assert!(hexadecimal("0x00000000000000000000000000000000", 16, "device ID").is_ok());
        assert!(hexadecimal("0x00", 16, "device ID").is_err());
    }

    #[test]
    fn extracts_identity_fields() {
        assert_eq!(
            json_string(r#"{"device_id":"0x01"}"#, "device_id").unwrap(),
            "0x01"
        );
    }
}
