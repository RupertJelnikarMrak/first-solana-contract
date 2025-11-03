import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { MyEscrow } from "../target/types/my_escrow";
import {
    getAssociatedTokenAddressSync,
    createMint,
} from "@solana/spl-token";

const MINT_DECIMALS = 9;

const FEE_MINT_KEYPAIR = anchor.web3.Keypair.generate();

async function initializePlatform() {
    console.log("Starting Platform Initialization Script...");

    const provider = anchor.AnchorProvider.env();
    anchor.setProvider(provider);
    const connection = provider.connection;
    const program = anchor.workspace.MyEscrow as Program<MyEscrow>;

    const platformAdmin = (provider.wallet as anchor.Wallet).payer;

    console.log(`Admin Wallet: ${platformAdmin.publicKey.toBase58()}`);
    console.log(`Fee Mint Keypair: ${FEE_MINT_KEYPAIR.publicKey.toBase58()}`);

    console.log("Creating Fee Mint on Devnet...");
    const mintFee = await createMint(
        connection,
        platformAdmin,
        platformAdmin.publicKey,
        null,
        MINT_DECIMALS,
        FEE_MINT_KEYPAIR
    );
    console.log(`-> Fee Mint Created: ${mintFee.toBase58()}`);

    const [platformConfigPDA] = anchor.web3.PublicKey.findProgramAddressSync(
        [Buffer.from("config")],
        program.programId
    );

    const feeVault = getAssociatedTokenAddressSync(
        mintFee,
        platformConfigPDA,
        true
    );

    console.log(`-> Platform Config PDA: ${platformConfigPDA.toBase58}`);
    console.log(`-> Fee Vault ATA Address: ${feeVault.toBase58()}`);

    console.log("Calling createdPlatformConfig instruction...");

    try {
        const tx = await program.methods
            .createPlatformConfig()
            .accounts({
                feeMint: mintFee,
            })
            .signers([platformAdmin])
            .rpc();

        console.log("Transaction succesful!");
        console.log(`Transaction signature: https://explorer.solana.com/tx/${tx}?cluster=devnet`)
    } catch (error) {
        console.error("Platform initialization failed:", error);
    }
}

initializePlatform()
