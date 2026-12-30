import type { components } from "./schema.ts";

type Schemas = components["schemas"];

export type ClientMessage = Schemas["ClientMessage"];
export type CreateRoom = Schemas["CreateRoom"];
export type ErrorBody = Schemas["ErrorBody"];
export type ErrorCode = Schemas["ErrorCode"];
export type JoinRoom = Schemas["JoinRoom"];
export type Joined = Schemas["Joined"];
export type LeaveRoom = Schemas["LeaveRoom"];
export type Media = Schemas["Media"];
export type Person = Schemas["Person"];
export type ReceivedEnvelope = Schemas["ReceivedEnvelope"];
export type ServerMessage = Schemas["ServerMessage"];
