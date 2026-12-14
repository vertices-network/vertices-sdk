// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.33;

import {VerticesAttestationRegistry as Legacy} from "../src/VerticesAttestationRegistry.sol";
import {VerticesAttestationRegistryV2 as Registry} from "../src/VerticesAttestationRegistryV2.sol";

interface Vm {
    function prank(address sender) external;
    function expectRevert(bytes4 selector) external;
    function expectRevert(bytes calldata reason) external;
    function snapshotState() external returns (uint256);
    function revertToState(uint256 snapshot) external returns (bool);
    function envOr(string calldata name, bytes calldata fallbackValue) external view returns (bytes memory);
}

contract CursorHarness is Registry {
    constructor() Registry(msg.sender) {}

    function setCursor(bytes16 id, uint64 sequence) external {
        _activeDevice(id).lastSequence = sequence;
    }
}

contract VerticesAttestationRegistryV2Test {
    Vm private constant vm = Vm(address(uint160(uint256(keccak256("hevm cheat code")))));
    bytes16 private constant ID = "vertices-device1";
    address private constant SENDER = address(0x1234);
    address private constant SECOND = address(0x5678);
    bytes32 private constant HASH = keccak256("test evidence");
    Registry private registry;

    function setUp() public {
        registry = new Registry(address(this));
        registry.registerDevice(ID, bytes32(uint256(1)), SENDER);
    }

    function commit(uint32 epoch, uint64 first, uint16 count) private {
        vm.prank(SENDER);
        registry.commitBatch(ID, HASH, epoch, first, count);
    }

    function singleton(uint64 sequence) private {
        vm.prank(SENDER);
        registry.commitObservation(ID, HASH, "ipfs://single", sequence, 1_725_000_000, hex"01");
    }

    function invalidSequence(uint64 previous, uint64 first) private {
        vm.expectRevert(abi.encodeWithSelector(Legacy.InvalidSequence.selector, previous, first));
    }

    // The cross-language test injects real Rust calldata and reads the emitted log
    // directly from Forge. Ordinary contract tests also exercise the same ABI.
    function testDemoCalldata() public {
        registry.activateBatchEpoch(ID, 1, 1);
        bytes memory data =
            vm.envOr("VERTICES_TEST_CALLDATA", abi.encodeCall(Registry.commitBatch, (ID, HASH, 1, 1, 5)));
        vm.prank(SENDER);
        (bool ok,) = address(registry).call(data);
        require(ok && registry.getDevice(ID).lastSequence == 5, "invalid demo call");
    }

    function testCutoverAndRotation() public {
        vm.expectRevert(Registry.InvalidEpoch.selector);
        commit(0, 1, 1);
        singleton(1);
        invalidSequence(1, 1);
        registry.activateBatchEpoch(ID, 1, 1);
        registry.activateBatchEpoch(ID, 1, 2);
        vm.expectRevert(Registry.BatchModeRequired.selector);
        singleton(2);
        vm.expectRevert(Registry.BatchModeRequired.selector);
        registry.rotateEd25519Key(ID, HASH);
        commit(1, 2, 5);
        registry.activateBatchEpoch(ID, 2, 7);
        vm.expectRevert(Registry.InvalidEpoch.selector);
        registry.activateBatchEpoch(ID, 1, 7);
        vm.expectRevert(Registry.InvalidEpoch.selector);
        commit(1, 7, 1);
        vm.expectRevert(Registry.InvalidEpoch.selector);
        commit(3, 7, 1);
        commit(2, 7, 256);
        require(registry.getDevice(ID).lastSequence == 262, "wrong boundary");
    }

    function testCompetingSubmissionsAndInvalidRanges() public {
        registry.activateBatchEpoch(ID, 1, 1);
        vm.expectRevert(Registry.InvalidCount.selector);
        commit(1, 1, 0);
        vm.expectRevert(Registry.InvalidCount.selector);
        commit(1, 1, 257);
        commit(1, 1, 5);
        invalidSequence(5, 1);
        vm.prank(SENDER);
        registry.commitBatch(ID, keccak256("competitor"), 1, 1, 4);
        invalidSequence(5, 3);
        commit(1, 3, 5);
        invalidSequence(5, 7);
        commit(1, 7, 1);
        commit(1, 6, 1);
    }

    function testPermissionsAndPermanentRevocation() public {
        vm.expectRevert(Legacy.Unauthorized.selector);
        vm.prank(SENDER);
        registry.activateBatchEpoch(ID, 1, 1);
        vm.expectRevert(Legacy.UnknownDevice.selector);
        registry.activateBatchEpoch(bytes16("unknown"), 1, 1);
        registry.activateBatchEpoch(ID, 1, 1);
        registry.rotateEvmAddress(ID, SECOND);
        vm.expectRevert(Legacy.Unauthorized.selector);
        commit(1, 1, 2);
        vm.prank(SECOND);
        registry.commitBatch(ID, HASH, 1, 1, 2);
        registry.revokeDevice(ID);
        vm.expectRevert(Legacy.RevokedDevice.selector);
        vm.prank(SECOND);
        registry.commitBatch(ID, HASH, 1, 3, 2);
        vm.expectRevert(Legacy.RevokedDevice.selector);
        registry.rotateEvmAddress(ID, SENDER);
        vm.expectRevert(Legacy.RevokedDevice.selector);
        registry.activateBatchEpoch(ID, 2, 3);
    }

    function testSequenceExhaustion() public {
        CursorHarness harness = new CursorHarness();
        registry = harness;
        registry.registerDevice(ID, HASH, SENDER);
        uint64 last = type(uint64).max;
        harness.setCursor(ID, last - 2);
        registry.activateBatchEpoch(ID, 1, last - 1);
        vm.expectRevert(Legacy.SequenceExhausted.selector);
        commit(1, last - 1, 3);
        commit(1, last - 1, 2);
        require(registry.getDevice(ID).lastSequence == last, "last sequence");
        vm.expectRevert(Legacy.SequenceExhausted.selector);
        commit(1, 1, 1);
        vm.expectRevert(Legacy.SequenceExhausted.selector);
        registry.activateBatchEpoch(ID, 2, 1);
    }

    function testReorgReplacesPendingRange() public {
        registry.activateBatchEpoch(ID, 1, 1);
        uint256 beforeCommit = vm.snapshotState();
        commit(1, 1, 5);
        require(vm.revertToState(beforeCommit), "failed to restore fork");
        require(registry.getDevice(ID).lastSequence == 0, "orphan advanced cursor");
        vm.prank(SENDER);
        registry.commitBatch(ID, keccak256("replacement"), 1, 1, 3);
        invalidSequence(3, 1);
        commit(1, 1, 5);
        commit(1, 4, 1);
    }
}
