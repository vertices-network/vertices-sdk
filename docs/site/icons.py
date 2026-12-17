"""24px line icons."""
PATHS = {
    'chip':'M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3M19 9h3m-3 6h3',
    'integrity':'M12 2l9 4v5q0 7-9 11Q3 18 3 11V6zM8 12l3 3 5-6',
    'offline':'M3 5h18v13H3zM8 21h8M12 18v3M8 11l3 3 5-6',
    'history':'M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l4 2',
    'menu':'M3 5h18M3 12h18M3 19h18',
    'search':'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0M15 15l6 6',
    'copy':'M9 8h11v13H9zM5 16H3V3h12v2',
    'theme':'M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1M17 12a5 5 0 1 1-10 0 5 5 0 0 1 10 0',
    'bot':'M4 7h16v13H4zM12 7V3h-2M2 12v3m20-3v3M9 12v2m6-2v2M10 17h4',
    'file':'M5 2h9l5 5v15H5zM14 2v6h5M8 12h8m-8 4h5',
    'chat':'M3 4h18v13H9l-6 4zM7 9h10m-10 4h6',
    'book':'M12 6Q7 3 2 5v14q5-2 10 1 5-3 10-1V5q-5-2-10 1v14',
    'lab':'M8 3h8m-6 0v7L4 20q0 1 1 1h14q1 0 1-1l-6-10V3M8 14h8',
    'box':'M12 2l10 5v10l-10 5-10-5V7zM2 7l10 5 10-5M12 12v10',
    'code':'M7 6l-6 6 6 6m10-12 6 6-6 6M14 3l-4 18',
    'tree':'M10 3h4v4h-4zM12 7v5M5 16v-4h14v4M3 16h4v4H3zM17 16h4v4h-4z',
    'github':'M9 22v-4c-4 1-4-2-6-3m12 7v-4c0-1-.3-1.6-1-2 3-.3 6-1.6 6-7 0-1.4-.5-2.6-1.5-3.5.2-.8.3-2-.2-3.5-1.7 0-3.1 1-4 1.6a11 11 0 0 0-5.5 0C8 3 6.5 2 5 2c-.6 1.5-.5 2.7-.3 3.5A5 5 0 0 0 3 9c0 5.4 3 6.7 6 7-.6.5-1 1-1 2',
}
ICONS = {key:f'<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>' for key,path in PATHS.items()}
