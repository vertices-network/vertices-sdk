idf_component_register(SRCS "main.c" INCLUDE_DIRS "." PRIV_REQUIRES esp_timer esp_hw_support)
add_prebuilt_library(vertices_rust "$ENV{BENCH_LIB}")
target_link_libraries(${COMPONENT_LIB} PRIVATE vertices_rust)
