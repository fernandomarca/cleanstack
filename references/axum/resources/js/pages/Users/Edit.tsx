import { Form, Head, Link } from '@inertiajs/react';

interface Props {
    user: {
        id: string;
        name: string;
        email: string;
        role: 'admin' | 'member';
        version: number;
    };
}

export default function Edit({ user }: Props) {
    return (
        <>
            <Head title={`Edit ${user.name}`} />

            <main className="flex min-h-screen items-center justify-center bg-[#FDFDFC] p-6 text-[#1b1b18] dark:bg-[#0a0a0a] dark:text-[#EDEDEC]">
                <div className="w-full max-w-sm rounded-lg bg-white p-8 shadow-[inset_0px_0px_0px_1px_rgba(26,26,0,0.16)] dark:bg-[#161615] dark:shadow-[inset_0px_0px_0px_1px_#fffaed2d]">
                    <div className="mb-6 flex items-center justify-between">
                        <h1 className="text-lg font-medium">Edit user</h1>
                        <Link href="/users" className="text-sm underline underline-offset-4">
                            View users
                        </Link>
                    </div>

                    <Form action={`/users/${user.id}`} method="put" className="flex flex-col gap-4">
                        {({ errors, processing }) => (
                            <>
                                <input type="hidden" name="expected_version" value={user.version} />
                                <Field label="Name" name="name" defaultValue={user.name} error={errors.name} />
                                <Field
                                    label="Email"
                                    name="email"
                                    type="email"
                                    defaultValue={user.email}
                                    error={errors.email}
                                />

                                <div className="flex flex-col gap-1">
                                    <label htmlFor="role" className="text-sm font-medium">
                                        Role
                                    </label>
                                    <select
                                        id="role"
                                        name="role"
                                        defaultValue={user.role}
                                        className="rounded-md border border-[#e3e3e0] bg-transparent px-3 py-2 text-sm dark:border-[#3E3E3A]"
                                    >
                                        <option value="member">Member</option>
                                        <option value="admin">Admin</option>
                                    </select>
                                    {errors.role && <p className="text-sm text-red-600">{errors.role}</p>}
                                </div>

                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#EDEDEC] dark:text-[#1b1b18]"
                                >
                                    {processing ? 'Saving...' : 'Save'}
                                </button>
                            </>
                        )}
                    </Form>
                </div>
            </main>
        </>
    );
}

interface FieldProps {
    label: string;
    name: string;
    type?: string;
    defaultValue: string;
    error?: string;
}

function Field({ label, name, type = 'text', defaultValue, error }: FieldProps) {
    return (
        <div className="flex flex-col gap-1">
            <label htmlFor={name} className="text-sm font-medium">
                {label}
            </label>
            <input
                id={name}
                name={name}
                type={type}
                defaultValue={defaultValue}
                className="rounded-md border border-[#e3e3e0] bg-transparent px-3 py-2 text-sm dark:border-[#3E3E3A]"
            />
            {error && <p className="text-sm text-red-600">{error}</p>}
        </div>
    );
}
