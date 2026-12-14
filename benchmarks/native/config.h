// Test-only portable build of mldsa-native from the locked aws-lc-sys source.
#pragma once
#define MLD_CONFIG_PARAMETER_SET 65
#define MLD_CONFIG_FIPS202_CUSTOM_HEADER "shake.h"
#define MLD_CONFIG_SERIAL_FIPS202_ONLY
#define MLD_CONFIG_NO_RANDOMIZED_API
#ifdef VERTICES_FULL
#define MLD_CONFIG_NAMESPACE_PREFIX vertices_full
#else
#define MLD_CONFIG_NAMESPACE_PREFIX vertices_mld
#define MLD_CONFIG_REDUCE_RAM
#endif
