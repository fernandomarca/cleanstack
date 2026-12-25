import '../css/app.css';
import { createInertiaApp } from '@inertiajs/react';

// Shared with the Laravel for Rust reference's `app.tsx`, minus Echo
// (`configureEcho` — realtime is this application's own client, subscribed
// by the pages that listen) and SSR (`serverHead`) yet: the Axum edge
// renders the shell and this bundle mounts into it (CSR).
void createInertiaApp({
    progress: {
        color: '#F53003',
    },
});
