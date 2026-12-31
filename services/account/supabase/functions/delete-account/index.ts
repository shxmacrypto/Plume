import { handle } from "./handler.js";

Deno.serve((req: Request) => handle(req, (name: string) => Deno.env.get(name)));
