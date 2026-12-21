import '../css/app.css';
import { createInertiaApp } from '@inertiajs/react';

// Shared with the Laravel for Rust reference's `app.tsx`, minus what phase 4
// brings: no Echo/realtime (`configureEcho`) and no SSR (`serverHead`) yet —
// the Axum edge renders the shell and this bundle mounts into it (CSR).
void createInertiaApp({
    progress: {
        color: '#F53003',
    },
});
