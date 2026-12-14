// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.33;

import {VerticesAttestationRegistry} from "./VerticesAttestationRegistry.sol";

/// @notice Fresh deployment supporting a one-way per-device cutover to hybrid batches.
/// @dev Epoch zero denotes the original singleton mode. Public keys, signatures and
///      the full SHA-384 Merkle root remain off-chain. The sender can consume a
///      sequence range even if the submitted digest has no valid evidence.
contract VerticesAttestationRegistryV2 is VerticesAttestationRegistry {
    error InvalidEpoch();
    error InvalidCount();
    error BatchModeRequired();

    mapping(bytes16 deviceId => uint32 epoch) public batchEpoch;

    event BatchEpochActivated(bytes16 indexed deviceId, uint32 epoch, uint64 firstSequence);
    event BatchCommitted(
        bytes16 indexed deviceId,
        bytes32 indexed evidenceHash,
        uint32 epoch,
        uint64 firstSequence,
        uint16 count,
        address indexed evmSender
    );

    constructor(address initialOwner) VerticesAttestationRegistry(initialOwner) {}

    /// @notice Close singleton mode or rotate a batch epoch at an exact boundary.
    /// @dev A competing commitment that moved the cursor invalidates this request.
    function activateBatchEpoch(bytes16 deviceId, uint32 epoch, uint64 firstSequence) external {
        if (msg.sender != owner) revert Unauthorized();
        Device storage device = _activeDevice(deviceId);
        if (epoch <= batchEpoch[deviceId]) revert InvalidEpoch();
        _checkNext(device.lastSequence, firstSequence);
        batchEpoch[deviceId] = epoch;
        emit BatchEpochActivated(deviceId, epoch, firstSequence);
    }

    /// @param evidenceHash SHA-256 of canonical CBOR [header_bytes, ed_signature, pq_signature].
    function commitBatch(bytes16 deviceId, bytes32 evidenceHash, uint32 epoch, uint64 firstSequence, uint16 count)
        external
    {
        Device storage device = _authorizedDevice(deviceId);
        if (epoch == 0 || epoch != batchEpoch[deviceId]) revert InvalidEpoch();
        if (count == 0 || count > 256) revert InvalidCount();
        _checkNext(device.lastSequence, firstSequence);
        if (count > type(uint64).max - device.lastSequence) revert SequenceExhausted();
        device.lastSequence += count;
        emit BatchCommitted(deviceId, evidenceHash, epoch, firstSequence, count, msg.sender);
    }

    function _checkNext(uint64 previous, uint64 first) private pure {
        if (previous == type(uint64).max) revert SequenceExhausted();
        if (first != previous + 1) revert InvalidSequence(previous, first);
    }

    function _requireObservationMode(bytes16 deviceId) internal view override {
        if (batchEpoch[deviceId] != 0) revert BatchModeRequired();
    }
}
