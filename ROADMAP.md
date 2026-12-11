# Dust DDS Roadmap

> [!NOTE]
> This roadmap outlines the current goals and areas of interest for **Dust DDS**. It is **not a commitment, guarantee, or fixed schedule**—priorities may shift based on community feedback, contributor interest, and project needs.
>
> Dust DDS does not follow a fixed release schedule; releases are published as features and fixes land.

## How to Contribute or Influence Priorities

- **Community contributions**: Before starting work on a roadmap item, please open or comment on a GitHub issue so we can align on scope and design. See [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines.
- **Commercial prioritization**: If an item is urgent for your organization, reach out via [s2e-systems.com](https://www.s2e-systems.com) for sponsored development or professional support.

---
### Planned Items

- [ ] No memory allocation
- [ ] TSN transport *(commercial offering)*
- [ ] ROS 2 `rmw` binding
- [ ] DDS Security (open-source behavior + commercial plugin)
- [ ] Ports to other operating systems (e.g., QNX)

### DDS Feature Completion

- [ ] Complete remaining DDS 1.4 API surface and unimplemented methods
- [ ] Add `ReadCondition`, `QueryCondition`, `GuardCondition`, and `MultiTopic` support
- [ ] Complete remaining QoS policies and enforcement (e.g., `Presentation`, `Ownership` / `OwnershipStrength`, `TimeBasedFilter`, `DestinationOrder`, `WriterDataLifecycle`, `ReaderDataLifecycle`, `DurabilityService`, `Transient` / `Persistent` durability)
- [ ] Full DDS-XTypes compliance:
  - [ ] Complete `TypeKind` coverage (`alias`, `bitset`, `map`, `char16`, `string16`, strongly connected components)
  - [ ] Finish `DynamicType` and `DynamicData` serialization/deserialization
  - [ ] Complete `TypeLookup` built-in service and type consistency enforcement
- [ ] Complete DDS-RTPS 2.5 protocol alignment and edge-case handling


