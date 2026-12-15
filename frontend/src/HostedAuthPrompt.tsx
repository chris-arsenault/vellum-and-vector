import { Brand } from "./Brand";
import { ErrorMessage } from "./ErrorMessage";
import type { HostedAuthState } from "./useHostedAuth";

export function HostedAuthPrompt({ auth }: { auth: HostedAuthState }) {
  return (
    <main className="welcome">
      <div className="welcome-card">
        <Brand />
        <h1>Your atlas</h1>
        <p>Sign in with your Ahara account to generate, edit, and reopen your maps.</p>
        <button className="primary" type="button" onClick={auth.signIn}>
          Sign in with Ahara
        </button>
        <ErrorMessage error={auth.error} />
      </div>
    </main>
  );
}
