import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { MyEscrow } from "../target/types/my_escrow";
import {
    getAssociatedTokenAddressSync,
    createMint,
    createAssociatedTokenAccount,
    mintTo,
    getAccount,
} from "@solana/spl-token";

import { expect, assert } from "chai";

describe("my_escrow", () => {
    // Configure the client to use the local cluster.
    const provider = anchor.AnchorProvider.env();
    anchor.setProvider(provider);

    const program = anchor.workspace.MyEscrow as Program<MyEscrow>;

    // --- ACTORS ---
    const platformAdmin = (provider.wallet as anchor.Wallet).payer;
    const initializer = anchor.web3.Keypair.generate();
    const taker = anchor.web3.Keypair.generate();

    // --- MINTS ---
    let mintA: anchor.web3.PublicKey;
    let mintB: anchor.web3.PublicKey;
    let mintFee: anchor.web3.PublicKey;
    const MINT_DECIMALS = 9; // Using 9 decimals for all tokens

    // --- PDAs & VAULTS ---
    let platformConfigPDA: anchor.web3.PublicKey;
    let feeVault: anchor.web3.PublicKey; // This is the ATA for the platform
    let escrowAccountPDA: anchor.web3.PublicKey;
    let tokenVaultATA: anchor.web3.PublicKey; // This is the ATA for the user escrow

    const getTokenBalance = async (tokenAccount: anchor.web3.PublicKey) => {
        try {
            const info = await getAccount(provider.connection, tokenAccount);
            return Number(info.amount) / 10 ** MINT_DECIMALS;
        } catch (e) {
            return 0; // Account may not exist yet
        }
    };

    before(async () => {
        const lamports = 0.1 * anchor.web3.LAMPORTS_PER_SOL;
        const sendSolTx = new anchor.web3.Transaction().add(
            anchor.web3.SystemProgram.transfer({
                fromPubkey: platformAdmin.publicKey,
                toPubkey: initializer.publicKey,
                lamports: lamports,
            }),
            anchor.web3.SystemProgram.transfer({
                fromPubkey: platformAdmin.publicKey,
                toPubkey: taker.publicKey,
                lamports: lamports,
            })
        );
        await provider.sendAndConfirm(sendSolTx, [platformAdmin]);

        // --- 2. Create Mints ---
        mintA = await createMint(
            provider.connection,
            initializer, // Payer
            initializer.publicKey, // Mint authority
            null,
            MINT_DECIMALS
        );

        mintB = await createMint(
            provider.connection,
            taker, // Payer
            taker.publicKey, // Mint authority
            null,
            MINT_DECIMALS
        );

        mintFee = await createMint(
            provider.connection,
            platformAdmin, // Payer
            platformAdmin.publicKey, // Mint authority
            null,
            MINT_DECIMALS
        );

        // --- 3. Find PDA Addresses ---
        [platformConfigPDA] = anchor.web3.PublicKey.findProgramAddressSync(
            [Buffer.from("config")],
            program.programId
        );

        // This is the *address* for the global fee vault ATA.
        // The account itself will be created by the admin in the first test.
        feeVault = getAssociatedTokenAddressSync(
            mintFee,
            platformConfigPDA,
            true // Allow PDA to be owner
        );

        [escrowAccountPDA] = anchor.web3.PublicKey.findProgramAddressSync(
            [Buffer.from("escrow"), initializer.publicKey.toBuffer()],
            program.programId
        );

        tokenVaultATA = getAssociatedTokenAddressSync(
            mintA,
            escrowAccountPDA,
            true // Allow PDA to be owner
        );
    });

    // --- Test 1: Platform Setup ---
    it("Creates the platform config (as admin)", async () => {
        await program.methods
            .createPlatformConfig()
            .accounts({
                admin: platformAdmin.publicKey,
                feeMint: mintFee, // Pass in the mint
            })
            .signers([platformAdmin])
            .rpc();

        // Verify data
        const configData = await program.account.platformConfig.fetch(
            platformConfigPDA
        );
        assert.ok(configData.admin.equals(platformAdmin.publicKey));
        assert.ok(configData.feeVault.equals(feeVault));

        // Verify the ATA was actually created and is owned by the PDA
        const feeVaultAccount = await getAccount(provider.connection, feeVault);
        assert.ok(feeVaultAccount.owner.equals(platformConfigPDA));
    });

    // --- Test 2: User Escrow Flow ---
    it("Creates a new user escrow", async () => {
        const initializerAmount = new anchor.BN(500 * 10 ** MINT_DECIMALS);
        const takerAmount = new anchor.BN(500 * 10 ** MINT_DECIMALS);
        const feeAmount = new anchor.BN(10 * 10 ** MINT_DECIMALS);

        await program.methods
            .initialize(initializerAmount, takerAmount, feeAmount) // <-- CORRECTED NAME
            .accounts({
                initializer: initializer.publicKey,
                mintOfTokenToHold: mintA,
                mintOfTokenToReceive: mintB,
                feeMint: mintFee,
            })
            .signers([initializer])
            .rpc();

        const escrowData = await program.account.escrowAccount.fetch(
            escrowAccountPDA
        );
        assert.ok(escrowData.initializer.equals(initializer.publicKey));
        assert.ok(escrowData.initializerAmount.eq(initializerAmount));
    });

    it("Deposits tokens into the user escrow", async () => {
        // Create and fund the initializer's Token A account
        const initializerTokenAccountA = await createAssociatedTokenAccount(
            provider.connection,
            initializer,
            mintA,
            initializer.publicKey
        );
        await mintTo(
            provider.connection,
            initializer, // Mint authority
            mintA,
            initializerTokenAccountA,
            initializer,
            1000 * 10 ** MINT_DECIMALS
        );

        const depositAmount = new anchor.BN(500 * 10 ** MINT_DECIMALS);

        await program.methods
            .deposit(depositAmount)
            .accounts({
                initializer: initializer.publicKey,
                initializerTokenAccount: initializerTokenAccountA,
                tokenVault: tokenVaultATA,
                mintOfTokenToHold: mintA,
            })
            .signers([initializer])
            .rpc();

        const vaultBalance = await getTokenBalance(tokenVaultATA);
        assert.strictEqual(vaultBalance, 500);
    });

    it("Takes the trade and pays fee to global vault", async () => {
        // Create and fund the taker's accounts
        const takerTokenAccountA = await createAssociatedTokenAccount(
            provider.connection,
            taker,
            mintA,
            taker.publicKey
        );
        const takerTokenAccountB = await createAssociatedTokenAccount(
            provider.connection,
            taker,
            mintB,
            taker.publicKey
        );
        const takerFeeTokenAccount = await createAssociatedTokenAccount(
            provider.connection,
            taker,
            mintFee,
            taker.publicKey
        );
        await mintTo(
            provider.connection,
            taker, // Mint authority
            mintB,
            takerTokenAccountB,
            taker,
            1000 * 10 ** MINT_DECIMALS
        );
        await mintTo(
            provider.connection,
            platformAdmin, // Mint authority
            mintFee,
            takerFeeTokenAccount,
            platformAdmin,
            100 * 10 ** MINT_DECIMALS
        );

        // Create the initializer's Token B account (to receive payment)
        const initializerTokenAccountB = await createAssociatedTokenAccount(
            provider.connection,
            initializer,
            mintB,
            initializer.publicKey
        );

        await program.methods
            .takeTrade()
            .accounts({
                taker: taker.publicKey,
                initializer: initializer.publicKey,
                tokenVault: tokenVaultATA,
                takerTokenAccount: takerTokenAccountB,
                feeVault: feeVault,
                takerFeeTokenAccount: takerFeeTokenAccount,
                takerTokenAccountA: takerTokenAccountA,
                initializerTokenAccount: initializerTokenAccountB,
                feeMint: mintFee,
            })
            .signers([taker])
            .rpc();

        // Check balances
        const initializerTokenBBalance = await getTokenBalance(
            initializerTokenAccountB
        );
        const takerTokenABalance = await getTokenBalance(takerTokenAccountA);
        const feeVaultBalance = await getTokenBalance(feeVault);

        assert.strictEqual(initializerTokenBBalance, 500);
        assert.strictEqual(takerTokenABalance, 500);
        assert.strictEqual(feeVaultBalance, 10);
    });

    // --- Test 3: Security & Admin ---
    it("Updates the platform fee vault (as admin)", async () => {
        // Create a *new* fee vault address (it doesn't need to exist yet)
        const newFeeVaultKeypair = anchor.web3.Keypair.generate();

        await program.methods
            .changeFeeVault() // <-- CORRECTED NAME
            .accounts({
                admin: platformAdmin.publicKey,
                newFeeVault: newFeeVaultKeypair.publicKey, // Just pass the pubkey
            })
            .signers([platformAdmin])
            .rpc();

        // Verify the config was updated
        const configData = await program.account.platformConfig.fetch(
            platformConfigPDA
        );
        assert.ok(configData.feeVault.equals(newFeeVaultKeypair.publicKey));
    });

    it("Fails to update vault as a non-admin", async () => {
        const newFeeVaultKeypair = anchor.web3.Keypair.generate();

        try {
            await program.methods
                .changeFeeVault() // <-- CORRECTED NAME
                .accounts({
                    admin: taker.publicKey, // <-- Taker is the signer
                    newFeeVault: newFeeVaultKeypair.publicKey,
                })
                .signers([taker]) // <-- Taker signs
                .rpc();

            assert.fail("Transaction should have failed!");
        } catch (err) {
            const anchorError = anchor.AnchorError.parse(err.logs);
            expect(anchorError.error.errorCode.code).to.equal("InvalidAdmin");
        }
    });

    // TODO: Write a check for the cancel function of the escrow contract
});
