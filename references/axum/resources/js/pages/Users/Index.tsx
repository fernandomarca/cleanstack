import { Head, Link, router, usePage } from '@inertiajs/react';
import { useEffect, useState, type FormEvent } from 'react';

import { realtime } from '../../realtime';

interface User {
    id: string;
    name: string;
    email: string;
    role: 'admin' | 'member';
    created_at: string;
}

interface UserCreatedPayload {
    user_id: string;
    created_by: string;
}

interface UserUpdatedPayload {
    user_id: string;
    updated_by: string;
}

interface UserRemovedPayload {
    user_id: string;
    removed_by: string;
}

interface PaginationLink {
    url: string | null;
    label: string;
    active: boolean;
}

interface Props {
    users: {
        data: User[];
        links: PaginationLink[];
        from: number | null;
        to: number | null;
        total: number;
    };
    filters: {
        search?: string | null;
    };
    auth: {
        user: { id: string; name: string; email: string; is_admin: boolean } | null;
    };
    broadcasting: {
        enabled: boolean;
    };
}

export default function Index({ users, filters, auth, broadcasting }: Props) {
    const { toast } = usePage().flash;
    const [search, setSearch] = useState(filters.search ?? '');
    const [notice, setNotice] = useState<string | null>(null);

    // The Laravel for Rust reference's Echo subscriptions, over this
    // application's own realtime client — only while broadcasting is on.
    useEffect(() => {
        if (!broadcasting.enabled) {
            return;
        }
        function refreshUsers(message: string) {
            setNotice(message);
            router.reload({ only: ['users'] });
        }
        const channel = realtime.private('users');
        const cancel = [
            channel.listen<UserCreatedPayload>('UserCreated', (event) =>
                refreshUsers(`User #${event.user_id} registered by #${event.created_by}.`),
            ),
            channel.listen<UserUpdatedPayload>('UserUpdated', (event) =>
                refreshUsers(`User #${event.user_id} updated by #${event.updated_by}.`),
            ),
            channel.listen<UserRemovedPayload>('UserRemoved', (event) =>
                refreshUsers(`User #${event.user_id} removed by #${event.removed_by}.`),
            ),
        ];
        return () => {
            for (const unsubscribe of cancel) {
                unsubscribe();
            }
        };
    }, [broadcasting.enabled]);

    function submit(event: FormEvent) {
        event.preventDefault();
        router.get('/users', search ? { search } : {}, { preserveState: true, replace: true });
    }

    return (
        <>
            <Head title="Users" />

            <main className="min-h-screen bg-[#FDFDFC] p-6 text-[#1b1b18] lg:p-12 dark:bg-[#0a0a0a] dark:text-[#EDEDEC]">
                <div className="mx-auto flex max-w-4xl flex-col gap-6">
                    <header className="flex items-center justify-between">
                        <h1 className="text-lg font-medium">Users</h1>
                        <div className="flex items-center gap-4 text-sm">
                            <span className="text-[#706f6c] dark:text-[#A1A09A]">{auth.user?.name}</span>
                            <Link href="/logout" method="post" as="button" className="underline underline-offset-4">
                                Log out
                            </Link>
                            {auth.user?.is_admin && (
                                <Link
                                    href="/users/create"
                                    className="rounded-md bg-[#1b1b18] px-4 py-2 font-medium text-white dark:bg-[#EDEDEC] dark:text-[#1b1b18]"
                                >
                                    New user
                                </Link>
                            )}
                        </div>
                    </header>

                    {notice && (
                        <div
                            role="status"
                            className="rounded-md bg-blue-50 p-3 text-sm text-blue-800 dark:bg-blue-950 dark:text-blue-200"
                        >
                            Live: {notice}
                        </div>
                    )}

                    {typeof toast === 'string' && (
                        <div
                            role="status"
                            className="rounded-md bg-green-50 p-3 text-sm text-green-800 dark:bg-green-950 dark:text-green-200"
                        >
                            {toast}
                        </div>
                    )}

                    <form onSubmit={submit} className="flex gap-2">
                        <input
                            type="search"
                            value={search}
                            onChange={(event) => setSearch(event.target.value)}
                            placeholder="Search by name or email"
                            className="grow rounded-md border border-[#e3e3e0] bg-transparent px-3 py-2 text-sm dark:border-[#3E3E3A]"
                        />
                        <button
                            type="submit"
                            className="rounded-md border border-[#e3e3e0] px-4 py-2 text-sm font-medium dark:border-[#3E3E3A]"
                        >
                            Search
                        </button>
                    </form>

                    <div className="overflow-hidden rounded-lg shadow-[inset_0px_0px_0px_1px_rgba(26,26,0,0.16)] dark:shadow-[inset_0px_0px_0px_1px_#fffaed2d]">
                        <table className="w-full text-left text-sm">
                            <thead className="border-b border-[#e3e3e0] dark:border-[#3E3E3A]">
                                <tr>
                                    <th className="px-4 py-3 font-medium">Name</th>
                                    <th className="px-4 py-3 font-medium">Email</th>
                                    <th className="px-4 py-3 font-medium">Role</th>
                                    <th className="px-4 py-3 font-medium">Registered</th>
                                    <th className="px-4 py-3" />
                                </tr>
                            </thead>
                            <tbody>
                                {users.data.map((user) => (
                                    <tr
                                        key={user.id}
                                        className="border-b border-[#e3e3e0] last:border-0 dark:border-[#3E3E3A]"
                                    >
                                        <td className="px-4 py-3">{user.name}</td>
                                        <td className="px-4 py-3">{user.email}</td>
                                        <td className="px-4 py-3 capitalize">{user.role}</td>
                                        <td className="px-4 py-3">{new Date(user.created_at).toLocaleDateString()}</td>
                                        <td className="flex justify-end gap-4 px-4 py-3">
                                            {auth.user?.is_admin && (
                                                <Link
                                                    href={`/users/${user.id}/edit`}
                                                    className="underline underline-offset-4"
                                                >
                                                    Edit
                                                </Link>
                                            )}
                                            {auth.user?.is_admin && user.id !== auth.user.id && (
                                                <Link
                                                    href={`/users/${user.id}`}
                                                    method="delete"
                                                    as="button"
                                                    preserveScroll
                                                    onBefore={() => confirm(`Remove ${user.name}?`)}
                                                    className="text-red-600 underline underline-offset-4"
                                                >
                                                    Remove
                                                </Link>
                                            )}
                                        </td>
                                    </tr>
                                ))}
                                {users.data.length === 0 && (
                                    <tr>
                                        <td
                                            colSpan={5}
                                            className="px-4 py-6 text-center text-[#706f6c] dark:text-[#A1A09A]"
                                        >
                                            No users found.
                                        </td>
                                    </tr>
                                )}
                            </tbody>
                        </table>
                    </div>

                    <footer className="flex items-center justify-between text-sm">
                        <span className="text-[#706f6c] dark:text-[#A1A09A]">
                            {users.total > 0 ? `${users.from}–${users.to} of ${users.total}` : '0 results'}
                        </span>
                        <Pagination links={users.links} />
                    </footer>
                </div>
            </main>
        </>
    );
}

function Pagination({ links }: { links: PaginationLink[] }) {
    if (links.length <= 3) {
        return null;
    }

    return (
        <nav className="flex gap-1">
            {links.map((link, index) =>
                link.url ? (
                    <Link
                        key={index}
                        href={link.url}
                        preserveState
                        className={`rounded-md px-3 py-1 ${link.active ? 'bg-[#1b1b18] text-white dark:bg-[#EDEDEC] dark:text-[#1b1b18]' : 'hover:bg-black/5 dark:hover:bg-white/10'}`}
                        dangerouslySetInnerHTML={{ __html: link.label }}
                    />
                ) : (
                    <span
                        key={index}
                        className="px-3 py-1 text-[#706f6c] dark:text-[#A1A09A]"
                        dangerouslySetInnerHTML={{ __html: link.label }}
                    />
                ),
            )}
        </nav>
    );
}
