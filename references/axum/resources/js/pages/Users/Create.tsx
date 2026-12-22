import { Form, Head, Link } from '@inertiajs/react';

export default function Create() {
    return (
        <>
            <Head title="Register user" />

            <main className="flex min-h-screen items-center justify-center bg-[#FDFDFC] p-6 text-[#1b1b18] dark:bg-[#0a0a0a] dark:text-[#EDEDEC]">
                <div className="w-full max-w-sm rounded-lg bg-white p-8 shadow-[inset_0px_0px_0px_1px_rgba(26,26,0,0.16)] dark:bg-[#161615] dark:shadow-[inset_0px_0px_0px_1px_#fffaed2d]">
                    <div className="mb-6 flex items-center justify-between">
                        <h1 className="text-lg font-medium">Register user</h1>
                        <Link href="/users" className="text-sm underline underline-offset-4">
                            View users
                        </Link>
                    </div>

                    <Form action="/users" method="post" resetOnSuccess className="flex flex-col gap-4">
                        {({ errors, processing }) => (
                            <>
                                <Field label="Name" name="name" error={errors.name} />
                                <Field label="Email" name="email" type="email" error={errors.email} />
                                <Field label="Password" name="password" type="password" error={errors.password} />
                                <Field label="Confirm password" name="password_confirmation" type="password" />

                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#EDEDEC] dark:text-[#1b1b18]"
                                >
                                    {processing ? 'Saving...' : 'Register'}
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
    error?: string;
}

function Field({ label, name, type = 'text', error }: FieldProps) {
    return (
        <div className="flex flex-col gap-1">
            <label htmlFor={name} className="text-sm font-medium">
                {label}
            </label>
            <input
                id={name}
                name={name}
                type={type}
                className="rounded-md border border-[#e3e3e0] bg-transparent px-3 py-2 text-sm dark:border-[#3E3E3A]"
            />
            {error && <p className="text-sm text-red-600">{error}</p>}
        </div>
    );
}
