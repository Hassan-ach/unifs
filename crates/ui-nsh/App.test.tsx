import { open, test } from "nsh/test";

test("app mounts", async () => {
  const app = await open(".");
  expect(app).toBeDefined();
});
